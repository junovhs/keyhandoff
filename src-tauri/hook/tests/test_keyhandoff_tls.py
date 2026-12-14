"""Run the Linux TLS hook against a local policy socket and a fake TLS writer."""

import ctypes
import errno
import os
from pathlib import Path
import socket
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor, wait
from tempfile import TemporaryDirectory
from threading import Event


STAND_IN = b"synthetic-placeholder"
TOKEN = "a" * 64
TLS_STUB = """
#include <stddef.h>

int SSL_write(void *ssl, const void *buf, int num) {
    return num;
}

int SSL_write_ex(void *ssl, const void *buf, size_t num, size_t *written) {
    *written = num;
    return 1;
}

const char *SSL_get_servername(const void *ssl, int type) {
    return ssl ? "blocked.test" : "allowed.test";
}
"""


def listener(path):
    server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    server.settimeout(5)
    server.bind(str(path))
    server.listen()
    return server


def policy_request(server):
    connection, _ = server.accept()
    try:
        connection.settimeout(5)
        with connection.makefile("rb") as request:
            assert request.readline() == f'{{"hook":"{TOKEN}"}}\n'.encode()
    except BaseException:
        connection.close()
        raise
    return connection


def check_concurrent(path, write):
    # The blocked destination comes after the hook's 64 swap slots are full.
    swaps = b"".join(f"stand-in-{i:02}\tallowed.test\t\n".encode() for i in range(64))
    policy = swaps + b"!blocked.test\n\n"
    second_started = Event()

    def second_write():
        second_started.set()
        return write(1, b"payload", 7)

    with listener(path) as server, ThreadPoolExecutor(max_workers=2) as pool:
        first = pool.submit(write, 1, b"payload", 7)
        with policy_request(server) as reply:
            second = pool.submit(second_write)
            assert second_started.wait(timeout=5)
            finished, _ = wait([first, second], timeout=0.25)
            reply.sendall(policy)
        assert not finished, "a TLS write returned before the policy was loaded"
        assert first.result(timeout=5) == -1, "the blocked destination was not enforced"
        assert second.result(timeout=5) == -1, "the second write missed the block"
        assert write(None, b"payload", 7) == 7, "loaded policy blocked an allowed write"


def check_retry(path, write, write_ex):
    assert write(None, STAND_IN, len(STAND_IN)) == -1, "TLS write failed open"
    assert ctypes.get_errno() == errno.ECONNREFUSED
    written = ctypes.c_size_t(99)
    assert write_ex(None, STAND_IN, len(STAND_IN), ctypes.byref(written)) == 0
    assert written.value == 0

    with listener(path) as server, ThreadPoolExecutor(max_workers=1) as pool:
        # One complete line alone is still missing the final blank line.
        send = pool.submit(write, None, STAND_IN, len(STAND_IN))
        with policy_request(server) as reply:
            reply.sendall(b"partial-placeholder\tallowed.test\t\n")
        assert send.result(timeout=5) == -1, "truncated policy was accepted"

        send = pool.submit(write, None, b"payload", 7)
        with policy_request(server) as reply:
            reply.sendall(b"\n")
        assert send.result(timeout=5) == 7, "the hook did not recover after IPC failure"


def run_case(case, path):
    native = ctypes.CDLL(None, use_errno=True)
    write = native.SSL_write
    write.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
    write.restype = ctypes.c_int
    write_ex = native.SSL_write_ex
    write_ex.argtypes = [
        ctypes.c_void_p, ctypes.c_char_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)
    ]
    write_ex.restype = ctypes.c_int
    if case == "concurrent":
        check_concurrent(path, write)
    else:
        check_retry(path, write, write_ex)
    print(f"PASS {case}")


def main():
    hook = Path(__file__).resolve().parents[1] / "keyhandoff_tls.c"
    with TemporaryDirectory(prefix="keyhandoff-tls-") as temporary:
        directory = Path(temporary)
        hook_library = directory / "hook.so"
        stub_library = directory / "stub.so"
        subprocess.run(
            ["cc", "-shared", "-fPIC", "-O2", str(hook), "-o", str(hook_library), "-ldl", "-pthread"],
            check=True,
        )
        subprocess.run(
            ["cc", "-shared", "-fPIC", "-x", "c", "-", "-o", str(stub_library)],
            input=TLS_STUB,
            text=True,
            check=True,
        )
        for case in ("concurrent", "retry"):
            endpoint = directory / case
            environment = dict(
                os.environ,
                KEYHANDOFF_HOOK=f"{TOKEN}:{endpoint}",
                LD_PRELOAD=f"{hook_library}:{stub_library}",
            )
            subprocess.run(
                [sys.executable, __file__, case, str(endpoint)],
                env=environment,
                check=True,
                timeout=15,
            )


if __name__ == "__main__":
    if len(sys.argv) == 1:
        main()
    else:
        run_case(sys.argv[1], Path(sys.argv[2]))
