/*
 * KeyHandoff's TLS hook, preloaded by `keyhandoff run` into the programs it
 * starts (LD_PRELOAD). The program holds a placeholder that looks like the
 * key. When an outgoing TLS write contains one, this checks the connection's
 * certificate itself, against the system's trusted roots rather than the
 * program's (which code in the program could change), and only when the
 * certificate is valid for one of the key's hosts asks KeyHandoff for the
 * real key, swaps it into a copy of the bytes being encrypted, writes them
 * and wipes the copy.
 *
 * A placeholder going anywhere else, as written or encoded (base64 up to
 * three levels deep, hex, percent-encoded, reversed), is a leak in the act, since nothing
 * legitimate sends it elsewhere: the write is refused before a byte leaves,
 * over TLS or a plain socket, and KeyHandoff is told where it was going. It
 * remembers that destination, and the hook refuses connections to it, and
 * to those in teammates' warnings, from then on.
 *
 * It interposes OpenSSL's SSL_write and SSL_write_ex, resolving everything it
 * calls at run time, so it needs no OpenSSL headers and works with 1.1 and 3.
 * A program that links OpenSSL statically, or uses another TLS library, isn't
 * covered; its placeholder goes out unchanged and the server refuses it.
 *
 * KEYHANDOFF_HOOK ("<64 hex token>:<key socket>") is read once at load and
 * removed from the environment before the program's own code starts. A
 * program it starts (exec, posix_spawn, system, popen) gets
 * "@<fd>:<key socket>" instead, with the token on an inherited pipe its own
 * hook reads once at load: a process's starting environment stays readable
 * at /proc/<pid>/environ to anything running as you, from exec until the
 * hook loads, so the token never goes there (SR-20).
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <pthread.h>
#include <spawn.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <arpa/inet.h>
#include <netdb.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <sys/uio.h>
#include <sys/un.h>
#include <time.h>
#include <unistd.h>

typedef struct ssl_st SSL;
typedef struct x509_st X509;
typedef struct x509_store_st X509_STORE;
typedef struct x509_store_ctx_st X509_STORE_CTX;
typedef struct stack_st STACK;

#define ENV_NAME "KEYHANDOFF_HOOK"
#define TOKEN_HEX 64
#define MAX_SWAPS 64
#define MAX_HOSTS 512
#define MAX_BLOCKED 128
/* Encoded forms of a placeholder the tripwire knows: base64 (standard,
 * three levels deep, at each byte offset; URL-safe, one level), hex,
 * percent-encoded and reversed. */
#define MAX_FORMS 64
#define TLSEXT_NAMETYPE_host_name 0
#define SSL_CTRL_MODE 33
#define SSL_MODE_ACCEPT_MOVING_WRITE_BUFFER 0x2L

extern char **environ;

static char hook_env[sizeof(ENV_NAME) + TOKEN_HEX + 1 + 108 + 1];
static char token[TOKEN_HEX + 1];
static char socket_path[108];
static int active;

struct swap {
    char *placeholder;
    size_t len;
    char hosts[MAX_HOSTS];
    char *ca;
    /* The first three forms are one level of standard base64, which the
     * swap can also decode, swap and encode again (HTTP Basic auth). */
    char *forms[MAX_FORMS];
    size_t form_len[MAX_FORMS];
    int nforms;
    /* Four-byte windows, hashed to one bit each in a 2^20-bit table: where
     * the placeholder or a form starts, and anywhere inside one. Every
     * pattern is at least `shortest` bytes, so a scan probes every
     * (`shortest` - 3)th position against `inner` and compares in full only
     * near a hit. */
    unsigned char *starts, *inner;
    size_t longest, shortest;
};
static struct swap swaps[MAX_SWAPS];
static int swap_count;
static char *blocked[MAX_BLOCKED];
static int blocked_count;
static atomic_int swaps_loaded;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
/* Set while this hook talks to KeyHandoff, so its own socket calls pass. */
static __thread int talking;

static void hp_init(void);

__attribute__((constructor)) static void hook_init(void) {
    char *value = getenv(ENV_NAME);
    if (!value) return;
    const char *sock;
    if (value[0] == '@') {
        /* Started by a hooked program: the token is on an inherited pipe. */
        char *end;
        long fd = strtol(value + 1, &end, 10);
        if (end == value + 1 || *end != ':' || fd < 0 || fd > 65535) {
            unsetenv(ENV_NAME);
            return;
        }
        sock = end + 1;
        size_t got = 0;
        while (got < TOKEN_HEX) {
            ssize_t r = read((int)fd, token + got, TOKEN_HEX - got);
            if (r < 0 && errno == EINTR) continue;
            if (r <= 0) break;
            got += (size_t)r;
        }
        close((int)fd);
        if (got != TOKEN_HEX || strlen(sock) >= sizeof socket_path) {
            explicit_bzero(token, sizeof token);
            unsetenv(ENV_NAME);
            return;
        }
    } else {
        if (strlen(value) < TOKEN_HEX + 2 || value[TOKEN_HEX] != ':' || strlen(value + TOKEN_HEX + 1) >= sizeof socket_path) return;
        memcpy(token, value, TOKEN_HEX);
        sock = value + TOKEN_HEX + 1;
    }
    strcpy(socket_path, sock);
    snprintf(hook_env, sizeof hook_env, "%s=%s:%s", ENV_NAME, token, socket_path);
    /* unsetenv only drops the pointer: the token would stay in the process's
     * first environment block, which /proc/<pid>/environ shows to anything
     * running as you. Overwrite it where it lies (from the runner, the
     * environment held it; from a hooked parent, only the pipe did). */
    if (value[0] != '@') memset(value, 'x', TOKEN_HEX);
    /* Node runs its own TLS; keyhandoff_node.cjs reads the token there and
     * removes it, from a copy outside that block. */
    char exe[4096];
    ssize_t n = readlink("/proc/self/exe", exe, sizeof exe - 1);
    exe[n > 0 ? n : 0] = 0;
    const char *base = strrchr(exe, '/');
    if (base && !strncmp(base + 1, "node", 4)) setenv(ENV_NAME, hook_env + sizeof ENV_NAME, 1);
    else unsetenv(ENV_NAME);
    hp_init();
    active = 1;
}

/* ---- Finding OpenSSL ---- */

static void *find(const char *name) {
    void *p = dlsym(RTLD_NEXT, name);
    if (p) return p;
    /* Python and others load libssl privately (RTLD_LOCAL), out of RTLD_NEXT's reach. */
    static const char *libs[] = {"libssl.so.3", "libssl.so.1.1", "libssl.so", "libcrypto.so.3", "libcrypto.so.1.1", 0};
    for (int i = 0; libs[i]; i++) {
        void *h = dlopen(libs[i], RTLD_NOW | RTLD_NOLOAD);
        if (h && (p = dlsym(h, name))) return p;
    }
    return 0;
}

#define REAL(ret, name, args) \
    static ret(*real_##name) args; \
    if (!real_##name) real_##name = (ret(*) args)find(#name);

/* ---- Talking to KeyHandoff ---- */

/* Connect to KeyHandoff and send one line; returns the socket, or -1. */
static int send_line(const char *line) {
    int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (fd < 0) return -1;
    struct sockaddr_un addr = {.sun_family = AF_UNIX};
    memcpy(addr.sun_path, socket_path, strlen(socket_path)); /* shorter than sun_path, checked at load */
    talking++;
    int connected = connect(fd, (struct sockaddr *)&addr, sizeof addr);
    talking--;
    if (connected < 0) {
        close(fd);
        return -1;
    }
    size_t sent = 0, n = strlen(line);
    while (sent < n) {
        talking++;
        ssize_t w = send(fd, line + sent, n - sent, MSG_NOSIGNAL);
        talking--;
        if (w <= 0) {
            close(fd);
            return -1;
        }
        sent += (size_t)w;
    }
    return fd;
}

/* Send one line and read one reply line into `out`. Returns its length, or -1. */
static int ask(const char *line, char *out, size_t cap) {
    int fd = send_line(line);
    if (fd < 0) return -1;
    size_t got = 0;
    while (got + 1 < cap) {
        ssize_t r = recv(fd, out + got, cap - 1 - got, 0);
        if (r <= 0) break;
        got += (size_t)r;
        if (memchr(out + got - r, '\n', (size_t)r)) break;
    }
    close(fd);
    out[got] = 0;
    char *end = memchr(out, '\n', got);
    if (!end) return -1;
    *end = 0;
    return (int)(end - out);
}

/* ---- Encoded forms ---- */

static const char B64[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
static const char B64URL[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

static size_t b64_encode(const unsigned char *in, size_t n, char *out, const char *alphabet, int pad) {
    size_t o = 0;
    for (size_t i = 0; i < n; i += 3) {
        unsigned v = (unsigned)in[i] << 16 | (i + 1 < n ? (unsigned)in[i + 1] << 8 : 0) | (i + 2 < n ? in[i + 2] : 0);
        size_t chars = n - i >= 3 ? 4 : n - i + 1;
        for (size_t k = 0; k < 4; k++) {
            if (k < chars) out[o++] = alphabet[v >> (18 - 6 * k) & 63];
            else if (pad) out[o++] = '=';
        }
    }
    return o;
}

static int b64_value(char c) {
    const char *at = c ? strchr(B64, c) : 0;
    return at ? (int)(at - B64) : -1;
}

/* Standard base64, padded or not; returns the length, or -1. */
static long b64_decode(const char *in, size_t n, unsigned char *out) {
    while (n && in[n - 1] == '=') n--;
    if (n % 4 == 1) return -1;
    size_t o = 0;
    unsigned v = 0;
    for (size_t i = 0; i < n; i++) {
        int d = b64_value(in[i]);
        if (d < 0) return -1;
        v = v << 6 | (unsigned)d;
        if (i % 4 == 3) {
            out[o++] = (unsigned char)(v >> 16);
            out[o++] = (unsigned char)(v >> 8);
            out[o++] = (unsigned char)v;
            v = 0;
        }
    }
    if (n % 4 == 2) out[o++] = (unsigned char)(v >> 4);
    if (n % 4 == 3) {
        out[o++] = (unsigned char)(v >> 10);
        out[o++] = (unsigned char)(v >> 2);
    }
    return (long)o;
}

static void add_form(struct swap *s, const char *form, size_t n) {
    if (s->nforms >= MAX_FORMS || n < 12) return;
    char *copy = malloc(n);
    if (!copy) return;
    memcpy(copy, form, n);
    s->forms[s->nforms] = copy;
    s->form_len[s->nforms++] = n;
}

/* The characters of `text`'s base64 that depend on nothing else, whatever
 * comes before it (0, 1 or 2 bytes, mod 3) or after it. */
static void add_base64(struct swap *s, const char *text, size_t n, const char *alphabet, int depth) {
    char *padded = malloc(n + 2), *enc = malloc((n + 2) / 3 * 4 + 4);
    if (!padded || !enc) {
        free(padded);
        free(enc);
        return;
    }
    for (size_t offset = 0; offset < 3; offset++) {
        memset(padded, 0, offset);
        memcpy(padded + offset, text, n);
        b64_encode((unsigned char *)padded, n + offset, enc, alphabet, 0);
        size_t skip = (offset * 8 + 5) / 6, keep = (n + offset) * 8 / 6;
        if (keep <= skip) continue;
        int first = s->nforms;
        add_form(s, enc + skip, keep - skip);
        if (depth > 1 && s->nforms > first) add_base64(s, s->forms[first], s->form_len[first], alphabet, depth - 1);
    }
    free(padded);
    free(enc);
}

static void add_forms(struct swap *s) {
    const char *p = s->placeholder;
    size_t n = s->len;
    add_base64(s, p, n, B64, 1); /* the first three: one level, for the swap */
    char *buf = malloc(n * 3 + 1);
    if (!buf) return;
    for (int upper = 0; upper < 2; upper++) {
        for (size_t i = 0; i < n; i++) snprintf(buf + 2 * i, 3, upper ? "%02X" : "%02x", (unsigned char)p[i]);
        add_form(s, buf, 2 * n);
        for (size_t i = 0; i < n; i++) snprintf(buf + 3 * i, 4, upper ? "%%%02X" : "%%%02x", (unsigned char)p[i]);
        add_form(s, buf, 3 * n);
    }
    for (size_t i = 0; i < n; i++) buf[i] = p[n - 1 - i];
    add_form(s, buf, n);
    free(buf);
    for (int i = 0, levels = s->nforms; i < 3 && i < levels; i++) add_base64(s, s->forms[i], s->form_len[i], B64, 2);
    add_base64(s, p, n, B64URL, 1);
}

#define WINDOW_BITS 20

static unsigned window(const unsigned char *p) {
    uint32_t v;
    memcpy(&v, p, 4);
    return (v * 2654435761u) >> (32 - WINDOW_BITS);
}

static void mark(unsigned char *bits, const char *p) {
    unsigned at = window((const unsigned char *)p);
    bits[at >> 3] |= (unsigned char)(1u << (at & 7));
}

static int marked(const unsigned char *bits, const unsigned char *p) {
    unsigned at = window(p);
    return bits[at >> 3] & (1u << (at & 7));
}

static void index_starts(struct swap *s) {
    s->starts = calloc((1u << WINDOW_BITS) / 8, 1);
    s->inner = calloc((1u << WINDOW_BITS) / 8, 1);
    if (!s->starts || !s->inner) {
        free(s->starts);
        free(s->inner);
        s->starts = s->inner = 0;
        return;
    }
    s->longest = s->shortest = s->len;
    for (int f = -1; f < s->nforms; f++) {
        const char *p = f < 0 ? s->placeholder : s->forms[f];
        size_t n = f < 0 ? s->len : s->form_len[f];
        if (n > s->longest) s->longest = n;
        if (n < s->shortest) s->shortest = n;
        mark(s->starts, p);
        for (size_t k = 0; k + 4 <= n; k++) mark(s->inner, p + k);
    }
}

/* 1: the placeholder as written; 2: in one level of standard base64; 3: in
 * another form; 0: none of them. */
static int found(const struct swap *s, const void *buf, size_t len) {
    const unsigned char *b = buf;
    if (!b) return 0;
    if (!s->starts || s->len < 12 || len < 12) {
        if (memmem(buf, len, s->placeholder, s->len)) return 1;
        for (int i = 0; i < s->nforms; i++)
            if (memmem(buf, len, s->forms[i], s->form_len[i])) return i < 3 ? 2 : 3;
        return 0;
    }
    int best = 0;
    size_t checked = 0; /* starts before this were already compared */
    for (size_t probe = 0; probe + 4 <= len; probe += s->shortest - 3) {
        if (!marked(s->inner, b + probe)) continue;
        /* A pattern holding this window starts at most `longest` - 4 bytes earlier. */
        size_t from = probe + 4 > s->longest ? probe + 4 - s->longest : 0;
        if (from < checked) from = checked;
        for (size_t i = from; i <= probe; i++) {
            if (!marked(s->starts, b + i)) continue;
            size_t left = len - i;
            if (s->len <= left && !memcmp(b + i, s->placeholder, s->len)) return 1;
            for (int f = 0; f < s->nforms; f++) {
                int kind = f < 3 ? 2 : 3;
                if ((!best || kind < best) && s->form_len[f] <= left && !memcmp(b + i, s->forms[f], s->form_len[f])) best = kind;
            }
        }
        checked = probe + 1;
    }
    return best;
}

static int is_b64_char(unsigned char c) {
    return c == '=' || b64_value((char)c) >= 0;
}

/* Swap the key into every base64 run in `buf` that decodes to text holding
 * the placeholder, encoding it again the same length. */
static void swap_base64(unsigned char *buf, size_t n, const struct swap *s, const char *key) {
    for (int f = 0; f < 3 && f < s->nforms; f++) {
        for (unsigned char *at = buf; (at = memmem(at, n - (size_t)(at - buf), s->forms[f], s->form_len[f]));) {
            size_t start = (size_t)(at - buf), end = start + s->form_len[f];
            while (start && is_b64_char(buf[start - 1]) && buf[start - 1] != '=') start--;
            while (end < n && is_b64_char(buf[end])) end++;
            size_t run = end - start;
            unsigned char *plain = malloc(run);
            char *enc = malloc(run + 4);
            long pn = plain && enc ? b64_decode((char *)buf + start, run, plain) : -1;
            if (pn > 0) {
                int changed = 0;
                for (unsigned char *p = plain; (p = memmem(p, (size_t)pn - (size_t)(p - plain), s->placeholder, s->len)); p += s->len) {
                    memcpy(p, key, s->len);
                    changed = 1;
                }
                size_t en = b64_encode(plain, (size_t)pn, enc, B64, buf[end - 1] == '=');
                if (changed && en == run) memcpy(buf + start, enc, run);
                explicit_bzero(plain, (size_t)pn);
                explicit_bzero(enc, en);
            }
            free(plain);
            free(enc);
            at = buf + end;
            if (end >= n) break;
        }
    }
}

/* The run's placeholders, "placeholder\thost,host\tca" per line, and
 * destinations to refuse, "!destination" per line. */
static int load_swaps(void) {
    const size_t capacity = 64 * 1024;
    char request[160], *reply = malloc(capacity);
    if (!reply) return 0;
    snprintf(request, sizeof request, "{\"hook\":\"%s\"}\n", token);
    int fd = send_line(request);
    if (fd < 0) {
        free(reply);
        return 0;
    }
    size_t got = 0;
    ssize_t received = 0;
    while (got < capacity) {
        received = recv(fd, reply + got, capacity - got, 0);
        if (received < 0 && errno == EINTR) continue;
        if (received <= 0) break;
        got += (size_t)received;
    }
    close(fd);
    /* The daemon ends even an empty policy with a blank line. Check it
     * before publishing anything so the next call can retry a failed load. */
    if (received != 0 || !got || reply[got - 1] != '\n' ||
        (got > 1 && reply[got - 2] != '\n')) {
        free(reply);
        return 0;
    }
    reply[got] = 0;
    char *save = 0;
    for (char *line = strtok_r(reply, "\n", &save); line; line = strtok_r(0, "\n", &save)) {
        if (*line == '!') {
            if (blocked_count < MAX_BLOCKED && line[1]) blocked[blocked_count++] = strdup(line + 1);
            continue;
        }
        if (swap_count >= MAX_SWAPS) continue;
        char *hosts = strchr(line, '\t');
        if (!hosts) continue;
        *hosts++ = 0;
        char *ca = strchr(hosts, '\t');
        if (ca) *ca++ = 0;
        struct swap *s = &swaps[swap_count];
        s->placeholder = strdup(line);
        s->len = strlen(line);
        snprintf(s->hosts, sizeof s->hosts, "%s", hosts);
        s->ca = ca && *ca ? strdup(ca) : 0;
        if (s->placeholder && s->len) {
            add_forms(s);
            index_starts(s);
            swap_count++;
        }
    }
    free(reply);
    return 1;
}

static int ensure_loaded(void) {
    if (atomic_load_explicit(&swaps_loaded, memory_order_acquire)) return 1;
    pthread_mutex_lock(&lock);
    int loaded = atomic_load_explicit(&swaps_loaded, memory_order_relaxed);
    if (!loaded && load_swaps()) {
        atomic_store_explicit(&swaps_loaded, 1, memory_order_release);
        loaded = 1;
    }
    pthread_mutex_unlock(&lock);
    return loaded;
}

static int is_blocked(const char *destination) {
    for (int i = 0; destination && *destination && i < blocked_count; i++)
        if (blocked[i] && !strcasecmp(blocked[i], destination)) return 1;
    return 0;
}

/* Say so on the program's stderr, past this hook. */
static void say(const char *what, const char *destination) {
    REAL(ssize_t, write, (int, const void *, size_t));
    char line[400];
    int n = snprintf(line, sizeof line, "KeyHandoff %s %s.\n", what, destination);
    if (real_write && n > 0) real_write(2, line, (size_t)n < sizeof line ? (size_t)n : sizeof line - 1);
}

/* Tell KeyHandoff a placeholder was stopped on its way to `destination`. */
static void report(const struct swap *s, const char *destination) {
    char safe[256], request[1024], reply[256];
    size_t k = 0;
    for (const char *c = destination; *c && k + 1 < sizeof safe; c++)
        if ((*c >= 'a' && *c <= 'z') || (*c >= 'A' && *c <= 'Z') || (*c >= '0' && *c <= '9') || strchr(".-:[]_", *c)) safe[k++] = *c;
    safe[k] = 0;
    snprintf(request, sizeof request, "{\"alert\":{\"token\":\"%s\",\"placeholder\":\"%s\",\"destination\":\"%s\"}}\n", token, s->placeholder, safe);
    ask(request, reply, sizeof reply);
    say("stopped a key's stand-in going to", destination);
}

/* The first placeholder in `buf`, if any. */
static const struct swap *placeholder_in(const void *buf, size_t len) {
    for (int i = 0; buf && i < swap_count; i++)
        if (found(&swaps[i], buf, len)) return &swaps[i];
    return 0;
}

/* "1.2.3.4:443" or "[::1]:443" for an internet address; empty otherwise. */
static void name_address(const struct sockaddr *sa, char *out, size_t cap) {
    char ip[INET6_ADDRSTRLEN] = "";
    *out = 0;
    if (sa && sa->sa_family == AF_INET) {
        const struct sockaddr_in *in = (const struct sockaddr_in *)sa;
        inet_ntop(AF_INET, &in->sin_addr, ip, sizeof ip);
        snprintf(out, cap, "%s:%u", ip, ntohs(in->sin_port));
    } else if (sa && sa->sa_family == AF_INET6) {
        const struct sockaddr_in6 *in6 = (const struct sockaddr_in6 *)sa;
        inet_ntop(AF_INET6, &in6->sin6_addr, ip, sizeof ip);
        snprintf(out, cap, "[%s]:%u", ip, ntohs(in6->sin6_port));
    }
}

/* Where an internet socket is connected; empty for anything else. */
static void peer_of(int fd, char *out, size_t cap) {
    struct sockaddr_storage ss;
    socklen_t len = sizeof ss;
    *out = 0;
    if (getpeername(fd, (struct sockaddr *)&ss, &len) == 0) name_address((struct sockaddr *)&ss, out, cap);
}

/* Whether an address, or its bare IP, is a refused destination. */
static int address_blocked(const char *address) {
    if (!*address || !blocked_count) return 0;
    if (is_blocked(address)) return 1;
    char ip[INET6_ADDRSTRLEN + 2];
    snprintf(ip, sizeof ip, "%s", address);
    char *colon = strrchr(ip, ':');
    if (colon) *colon = 0;
    char *bare = ip[0] == '[' ? ip + 1 : ip;
    char *close = strchr(bare, ']');
    if (close) *close = 0;
    return is_blocked(bare);
}

static void wipe(char *copy, size_t len);

/* ---- Checking the connection ---- */

static X509_STORE *system_store, *ca_stores[MAX_SWAPS];
static char *ca_paths[MAX_SWAPS];

/* Trusted roots: the system's default bundle and folder (not SSL_CERT_FILE,
 * which whoever starts the program can set), plus the key's own CA if it has one. */
static X509_STORE *store_for(const char *ca) {
    REAL(X509_STORE *, X509_STORE_new, (void));
    REAL(int, X509_STORE_load_locations, (X509_STORE *, const char *, const char *));
    REAL(const char *, X509_get_default_cert_file, (void));
    REAL(const char *, X509_get_default_cert_dir, (void));
    if (!real_X509_STORE_new || !real_X509_STORE_load_locations || !real_X509_get_default_cert_file || !real_X509_get_default_cert_dir) return 0;
    X509_STORE **slot = &system_store;
    if (ca) {
        int i = 0;
        while (i < MAX_SWAPS && ca_paths[i] && strcmp(ca_paths[i], ca)) i++;
        if (i == MAX_SWAPS) return 0;
        if (!ca_paths[i]) ca_paths[i] = strdup(ca);
        slot = &ca_stores[i];
    }
    if (!*slot) {
        X509_STORE *store = real_X509_STORE_new();
        if (!store) return 0;
        real_X509_STORE_load_locations(store, real_X509_get_default_cert_file(), 0);
        real_X509_STORE_load_locations(store, 0, real_X509_get_default_cert_dir());
        if (ca) real_X509_STORE_load_locations(store, ca, 0);
        *slot = store;
    }
    return *slot;
}

/* Whether the peer's chain verifies and its certificate is valid for one of
 * `hosts` (comma-separated); the matching host goes in `matched`. */
static int verified(SSL *ssl, const char *hosts, const char *ca, char *matched, size_t cap) {
    REAL(X509 *, SSL_get1_peer_certificate, (const SSL *));
    REAL(X509 *, SSL_get_peer_certificate, (const SSL *));
    REAL(STACK *, SSL_get_peer_cert_chain, (const SSL *));
    REAL(X509_STORE_CTX *, X509_STORE_CTX_new, (void));
    REAL(int, X509_STORE_CTX_init, (X509_STORE_CTX *, X509_STORE *, X509 *, STACK *));
    REAL(int, X509_verify_cert, (X509_STORE_CTX *));
    REAL(void, X509_STORE_CTX_free, (X509_STORE_CTX *));
    REAL(int, X509_check_host, (X509 *, const char *, size_t, unsigned int, char **));
    REAL(void, X509_free, (X509 *));
    X509 *(*peer_cert)(const SSL *) = real_SSL_get1_peer_certificate ? real_SSL_get1_peer_certificate : real_SSL_get_peer_certificate;
    if (!peer_cert || !real_SSL_get_peer_cert_chain || !real_X509_STORE_CTX_new || !real_X509_STORE_CTX_init || !real_X509_verify_cert ||
        !real_X509_STORE_CTX_free || !real_X509_check_host || !real_X509_free)
        return 0;
    X509 *leaf = peer_cert(ssl);
    if (!leaf) return 0;
    int ok = 0;
    X509_STORE *store = store_for(ca);
    X509_STORE_CTX *ctx = store ? real_X509_STORE_CTX_new() : 0;
    if (ctx && real_X509_STORE_CTX_init(ctx, store, leaf, real_SSL_get_peer_cert_chain(ssl)) == 1 && real_X509_verify_cert(ctx) == 1) {
        char list[MAX_HOSTS];
        snprintf(list, sizeof list, "%s", hosts);
        char *save = 0;
        for (char *host = strtok_r(list, ",", &save); host && !ok; host = strtok_r(0, ",", &save)) {
            if (real_X509_check_host(leaf, host, strlen(host), 0, 0) == 1) {
                snprintf(matched, cap, "%s", host);
                ok = 1;
            }
        }
    }
    if (ctx) real_X509_STORE_CTX_free(ctx);
    real_X509_free(leaf);
    return ok;
}

static int unhex(char c) {
    return c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
}

/* Ask KeyHandoff for the key behind `s`, for `host`. It must be exactly as
 * long as the placeholder; `key` gets it, and the caller wipes it. */
static int fetch(const struct swap *s, const char *host, char *key) {
    char request[1024], reply[4096];
    snprintf(request, sizeof request, "{\"swap\":{\"token\":\"%s\",\"placeholder\":\"%s\",\"host\":\"%s\"}}\n", token, s->placeholder, host);
    int n = ask(request, reply, sizeof reply);
    int ok = n == (int)(3 + 2 * s->len) && !strncmp(reply, "ok ", 3);
    for (size_t i = 0; ok && i < s->len; i++) {
        int hi = unhex(reply[3 + 2 * i]), lo = unhex(reply[4 + 2 * i]);
        if (hi < 0 || lo < 0) ok = 0;
        else key[i] = (char)(hi << 4 | lo);
    }
    explicit_bzero(reply, sizeof reply);
    return ok;
}

/* The name a TLS connection was opened for (SNI), or its peer's address. */
static void destination_of(SSL *ssl, char *out, size_t cap) {
    REAL(const char *, SSL_get_servername, (const SSL *, int));
    REAL(int, SSL_get_fd, (const SSL *));
    const char *name = real_SSL_get_servername ? real_SSL_get_servername(ssl, TLSEXT_NAMETYPE_host_name) : 0;
    if (name && *name) {
        snprintf(out, cap, "%s", name);
        return;
    }
    *out = 0;
    if (real_SSL_get_fd) peer_of(real_SSL_get_fd(ssl), out, cap);
    if (!*out) snprintf(out, cap, "an unknown server");
}

/* Whether this TLS connection is to a refused destination: by the name it
 * was opened for, a name its certificate is valid for, or its address. */
static int tls_blocked(SSL *ssl, const char *destination) {
    if (!blocked_count) return 0;
    if (is_blocked(destination)) return 1;
    REAL(int, SSL_get_fd, (const SSL *));
    char address[80] = "";
    if (real_SSL_get_fd) peer_of(real_SSL_get_fd(ssl), address, sizeof address);
    if (address_blocked(address)) return 1;
    REAL(X509 *, SSL_get1_peer_certificate, (const SSL *));
    REAL(X509 *, SSL_get_peer_certificate, (const SSL *));
    REAL(int, X509_check_host, (X509 *, const char *, size_t, unsigned int, char **));
    REAL(void, X509_free, (X509 *));
    X509 *(*peer_cert)(const SSL *) = real_SSL_get1_peer_certificate ? real_SSL_get1_peer_certificate : real_SSL_get_peer_certificate;
    X509 *leaf = peer_cert ? peer_cert(ssl) : 0;
    int hit = 0;
    for (int i = 0; leaf && real_X509_check_host && i < blocked_count && !hit; i++)
        hit = blocked[i] && real_X509_check_host(leaf, blocked[i], strlen(blocked[i]), 0, 0) == 1;
    if (leaf && real_X509_free) real_X509_free(leaf);
    return hit;
}

/* ---- HTTP/2 ----
 * HTTP/2 compresses headers (HPACK) before they reach SSL_write, usually
 * with a Huffman code, so a placeholder in a header isn't there as written.
 * On a connection that chose h2, the hook follows the frames from the
 * connection preface on, decodes each complete header block's string
 * literals, swaps placeholders where the connection allows, and encodes
 * the string again the same way (same representation, same table effect:
 * the key is as long as its placeholder, so table sizes don't change). A
 * header block split over CONTINUATION frames or writes isn't rewritten. */

#include "hpack_huffman.h"

#define H2_PREFACE "PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n"
#define H2_CONNS 128

static unsigned short hp_sorted[257];
static unsigned int hp_first[31];
static int hp_count[31], hp_index[31];

/* Canonical decoding tables: symbols in code order, and where each length starts. */
static void hp_init(void) {
    int k = 0;
    for (int len = 1; len <= 30; len++) {
        hp_index[len] = k;
        for (int sym = 0; sym < 257; sym++)
            if (hpack_lengths[sym] == len) hp_sorted[k++] = (unsigned short)sym;
        hp_count[len] = k - hp_index[len];
        hp_first[len] = hp_count[len] ? hpack_codes[hp_sorted[hp_index[len]]] : 0;
    }
}

static long hp_decode(const unsigned char *in, size_t n, unsigned char *out, size_t cap) {
    unsigned int code = 0;
    int len = 0;
    size_t o = 0;
    for (size_t i = 0; i < n; i++) {
        for (int bit = 7; bit >= 0; bit--) {
            code = code << 1 | ((in[i] >> bit) & 1);
            if (++len > 30) return -1;
            if (hp_count[len] && code >= hp_first[len] && code - hp_first[len] < (unsigned)hp_count[len]) {
                int sym = hp_sorted[hp_index[len] + (int)(code - hp_first[len])];
                if (sym == 256 || o >= cap) return -1;
                out[o++] = (unsigned char)sym;
                code = 0;
                len = 0;
            }
        }
    }
    /* What's left is padding: under 8 bits, all ones. */
    if (len > 7 || code != (1u << len) - 1) return -1;
    return (long)o;
}

static size_t hp_encode(const unsigned char *in, size_t n, unsigned char *out) {
    unsigned long long bits = 0;
    int held = 0;
    size_t o = 0;
    for (size_t i = 0; i < n; i++) {
        bits = bits << hpack_lengths[in[i]] | hpack_codes[in[i]];
        held += hpack_lengths[in[i]];
        while (held >= 8) {
            held -= 8;
            out[o++] = (unsigned char)(bits >> held);
        }
        bits &= (1ULL << held) - 1;
    }
    if (held) out[o++] = (unsigned char)(bits << (8 - held) | ((1u << (8 - held)) - 1));
    return o;
}

static int hp_int(const unsigned char *p, size_t n, size_t *i, int prefix, size_t *out) {
    if (*i >= n) return 0;
    size_t max = (1u << prefix) - 1, v = p[(*i)++] & max;
    if (v < max) {
        *out = v;
        return 1;
    }
    for (int shift = 0; *i < n && shift <= 21; shift += 7) {
        unsigned char b = p[(*i)++];
        v += (size_t)(b & 0x7f) << shift;
        if (!(b & 0x80)) {
            *out = v;
            return 1;
        }
    }
    return 0;
}

static size_t hp_put_int(unsigned char *o, unsigned char high, int prefix, size_t v) {
    size_t max = (1u << prefix) - 1, k = 1;
    if (v < max) {
        o[0] = (unsigned char)(high | v);
        return 1;
    }
    o[0] = (unsigned char)(high | max);
    for (v -= max; v >= 128; v >>= 7) o[k++] = (unsigned char)(v & 0x7f) | 0x80;
    o[k++] = (unsigned char)v;
    return k;
}

/* Where each connection is in its frames: bytes of a frame still to come. */
struct h2conn {
    SSL *ssl;
    size_t skip;
};
static struct h2conn h2conns[H2_CONNS];
static pthread_mutex_t h2lock = PTHREAD_MUTEX_INITIALIZER;

/* What a write does to that, applied once the write goes through. */
struct h2plan {
    int track; /* 1: from the preface, 2: carry on, 0: nothing to do */
    int lost;  /* stop following this connection */
    size_t skip;
};

static struct h2conn *h2_find(SSL *ssl) {
    for (int i = 0; i < H2_CONNS; i++)
        if (h2conns[i].ssl == ssl) return &h2conns[i];
    return 0;
}

static void h2_commit(SSL *ssl, const struct h2plan *plan) {
    if (!plan->track) return;
    pthread_mutex_lock(&h2lock);
    struct h2conn *c = h2_find(ssl);
    if (!c && plan->track == 1) c = h2_find(0);
    if (!c && plan->track == 1) c = &h2conns[(size_t)ssl / 64 % H2_CONNS];
    if (c) {
        c->ssl = plan->lost ? 0 : ssl;
        c->skip = plan->skip;
    }
    pthread_mutex_unlock(&h2lock);
}

static int is_h2(SSL *ssl) {
    REAL(void, SSL_get0_alpn_selected, (const SSL *, const unsigned char **, unsigned int *));
    const unsigned char *alpn = 0;
    unsigned int n = 0;
    if (real_SSL_get0_alpn_selected) real_SSL_get0_alpn_selected(ssl, &alpn, &n);
    return n == 2 && alpn && !memcmp(alpn, "h2", 2);
}

/* What this write does with each placeholder on this connection. */
enum { UNDECIDED, SWAP, ELSEWHERE, NO_KEY };
struct verdict {
    int state;
    char *key;
};

/* Verdicts already reached, so a keep-alive connection's certificate chain
 * isn't verified again on every request. An entry holds for the same
 * connection object showing the same leaf certificate (by its signature,
 * which no other certificate has), for at most a minute: a reused object
 * talking to another server shows another certificate and misses. */
#define VERDICTS 64
struct cached {
    SSL *ssl;
    int swap;
    unsigned char leaf[512];
    int leaf_n;
    time_t at;
    char host[256]; /* empty: not verified for this key */
};
static struct cached verdicts[VERDICTS];
static int verdict_next;
static pthread_mutex_t verdict_lock = PTHREAD_MUTEX_INITIALIZER;

/* The leaf certificate's signature bytes, as its identity; their length, or 0. */
static int leaf_id(SSL *ssl, unsigned char out[512]) {
    REAL(X509 *, SSL_get1_peer_certificate, (const SSL *));
    REAL(X509 *, SSL_get_peer_certificate, (const SSL *));
    REAL(void, X509_get0_signature, (const void **, const void **, const X509 *));
    REAL(int, ASN1_STRING_length, (const void *));
    REAL(const unsigned char *, ASN1_STRING_get0_data, (const void *));
    REAL(void, X509_free, (X509 *));
    X509 *(*peer_cert)(const SSL *) = real_SSL_get1_peer_certificate ? real_SSL_get1_peer_certificate : real_SSL_get_peer_certificate;
    if (!peer_cert || !real_X509_get0_signature || !real_ASN1_STRING_length || !real_ASN1_STRING_get0_data || !real_X509_free) return 0;
    X509 *leaf = peer_cert(ssl);
    if (!leaf) return 0;
    const void *sig = 0, *alg = 0;
    real_X509_get0_signature(&sig, &alg, leaf);
    int n = sig ? real_ASN1_STRING_length(sig) : 0;
    if (n <= 0 || n > 512) n = 0;
    else memcpy(out, real_ASN1_STRING_get0_data(sig), (size_t)n);
    real_X509_free(leaf);
    return n;
}

/* Whether this connection is verified for swap `i`'s key, through the cache. */
static int verified_cached(SSL *ssl, int i, char *host, size_t cap) {
    const struct swap *s = &swaps[i];
    unsigned char leaf[512];
    int leaf_n = leaf_id(ssl, leaf);
    if (!leaf_n) return verified(ssl, s->hosts, s->ca, host, cap);
    time_t now = time(0);
    pthread_mutex_lock(&verdict_lock);
    for (int k = 0; k < VERDICTS; k++) {
        struct cached *c = &verdicts[k];
        if (c->ssl == ssl && c->swap == i && now - c->at < 60 && c->leaf_n == leaf_n && !memcmp(c->leaf, leaf, (size_t)leaf_n)) {
            snprintf(host, cap, "%s", c->host);
            pthread_mutex_unlock(&verdict_lock);
            return *host != 0;
        }
    }
    pthread_mutex_unlock(&verdict_lock);
    int ok = verified(ssl, s->hosts, s->ca, host, cap);
    pthread_mutex_lock(&verdict_lock);
    struct cached *c = &verdicts[verdict_next++ % VERDICTS];
    c->ssl = ssl;
    c->swap = i;
    memcpy(c->leaf, leaf, (size_t)leaf_n);
    c->leaf_n = leaf_n;
    c->at = now;
    snprintf(c->host, sizeof c->host, "%s", ok ? host : "");
    pthread_mutex_unlock(&verdict_lock);
    return ok;
}

static int decide(SSL *ssl, const char *destination, int i, struct verdict *v) {
    if (v[i].state == UNDECIDED) {
        const struct swap *s = &swaps[i];
        char host[256];
        v[i].state = ELSEWHERE;
        if (!tls_blocked(ssl, destination) && verified_cached(ssl, i, host, sizeof host)) {
            v[i].state = NO_KEY; /* the right server, but the run is over: the placeholder goes */
            v[i].key = malloc(s->len);
            if (v[i].key && fetch(s, host, v[i].key)) v[i].state = SWAP;
        }
    }
    return v[i].state;
}

/* Swap placeholders in `text` (decoded header value or body) where allowed.
 * Returns -1 if one would go elsewhere (its index in *leak), else whether
 * anything changed. */
static int swap_in(SSL *ssl, const char *destination, unsigned char *text, size_t n, struct verdict *v, int *leak) {
    int changed = 0;
    for (int i = 0; i < swap_count; i++) {
        const struct swap *s = &swaps[i];
        if (!found(s, text, n)) continue;
        int state = decide(ssl, destination, i, v);
        if (state == ELSEWHERE) {
            *leak = i;
            return -1;
        }
        if (state != SWAP) continue;
        for (unsigned char *at = text; (at = memmem(at, n - (size_t)(at - text), s->placeholder, s->len)); at += s->len) memcpy(at, v[i].key, s->len);
        swap_base64(text, n, s, v[i].key);
        changed = 1;
    }
    return changed;
}

/* A header block with its value strings swapped, in a new buffer, or null
 * when nothing changed or it can't be read. */
static unsigned char *h2_block(SSL *ssl, const char *destination, const unsigned char *b, size_t n, size_t *out_n, struct verdict *v, int *leak) {
    unsigned char *out = 0, *text = 0;
    size_t o = 0, copied = 0, i = 0;
    while (i < n) {
        size_t value;
        unsigned char first = b[i];
        if (first & 0x80) { /* indexed */
            if (!hp_int(b, n, &i, 7, &value)) goto unreadable;
            continue;
        }
        if ((first & 0xe0) == 0x20) { /* table size update */
            if (!hp_int(b, n, &i, 5, &value)) goto unreadable;
            continue;
        }
        size_t name;
        if (!hp_int(b, n, &i, (first & 0xc0) == 0x40 ? 6 : 4, &name)) goto unreadable;
        for (int part = name ? 1 : 0; part < 2; part++) { /* a literal name, then the value */
            size_t at = i, len;
            int huffman = i < n && (b[i] & 0x80);
            if (!hp_int(b, n, &i, 7, &len) || len > n - i) goto unreadable;
            if (part == 0) {
                i += len;
                continue;
            }
            size_t cap = len * 8 / 5 + 1;
            text = malloc(cap);
            if (!text) goto unreadable;
            long tn = huffman ? hp_decode(b + i, len, text, cap) : (long)len;
            if (!huffman) memcpy(text, b + i, len);
            i += len;
            if (tn < 0) goto unreadable;
            int changed = swap_in(ssl, destination, text, (size_t)tn, v, leak);
            if (changed < 0) goto unreadable;
            if (changed) {
                if (!out && !(out = malloc(n * 4 + 64))) goto unreadable;
                memcpy(out + o, b + copied, at - copied);
                o += at - copied;
                if (huffman) {
                    unsigned char *enc = malloc((size_t)tn * 4 + 8);
                    if (!enc) goto unreadable;
                    size_t en = hp_encode(text, (size_t)tn, enc);
                    o += hp_put_int(out + o, 0x80, 7, en);
                    memcpy(out + o, enc, en);
                    o += en;
                    explicit_bzero(enc, en);
                    free(enc);
                } else {
                    o += hp_put_int(out + o, 0, 7, (size_t)tn);
                    memcpy(out + o, text, (size_t)tn);
                    o += (size_t)tn;
                }
                copied = i;
            }
            explicit_bzero(text, cap);
            free(text);
            text = 0;
        }
    }
    if (!out) return 0;
    memcpy(out + o, b + copied, n - copied);
    *out_n = o + n - copied;
    return out;
unreadable:
    if (text) {
        explicit_bzero(text, 1);
        free(text);
    }
    if (out) {
        explicit_bzero(out, o);
        free(out);
    }
    return 0;
}

/* The write with its HTTP/2 header blocks swapped, in a new buffer, or null
 * when nothing changed (or this isn't an HTTP/2 connection being followed). */
static unsigned char *h2_rewrite(SSL *ssl, const char *destination, const unsigned char *b, size_t n, size_t *out_n, struct verdict *v, int *leak,
                                 struct h2plan *plan) {
    size_t pos = 0;
    plan->track = 0;
    if (n >= 24 && !memcmp(b, H2_PREFACE, 24)) {
        plan->track = 1;
        pos = 24;
    } else {
        pthread_mutex_lock(&h2lock);
        struct h2conn *c = h2_find(ssl);
        size_t skip = c ? c->skip : 0;
        pthread_mutex_unlock(&h2lock);
        if (!c) return 0;
        plan->track = 2;
        if (skip >= n) {
            plan->skip = skip - n;
            return 0;
        }
        pos = skip;
    }
    plan->skip = 0;
    plan->lost = 0;
    unsigned char *out = 0;
    size_t o = 0, copied = 0;
    while (pos < n) {
        if (n - pos < 9) {
            plan->lost = 1; /* a frame header split between writes */
            break;
        }
        size_t len = (size_t)b[pos] << 16 | (size_t)b[pos + 1] << 8 | b[pos + 2], end = pos + 9 + len;
        unsigned char type = b[pos + 3], flags = b[pos + 4];
        if (end > n) {
            plan->skip = end - n;
            break;
        }
        if (type == 1 && (flags & 0x4)) { /* HEADERS with END_HEADERS */
            size_t p = pos + 9, pad = 0;
            if (flags & 0x8) pad = b[p++];
            if (flags & 0x20) p += 5;
            if (p + pad <= end) {
                size_t block_n = 0;
                unsigned char *block = h2_block(ssl, destination, b + p, end - pad - p, &block_n, v, leak);
                if (*leak >= 0) break;
                size_t frame = (p - pos - 9) + block_n + pad;
                if (block && frame <= 0xffffff) {
                    if (!out && !(out = malloc(n * 4 + 64))) break;
                    memcpy(out + o, b + copied, pos - copied);
                    o += pos - copied;
                    out[o++] = (unsigned char)(frame >> 16);
                    out[o++] = (unsigned char)(frame >> 8);
                    out[o++] = (unsigned char)frame;
                    memcpy(out + o, b + pos + 3, p - pos - 3);
                    o += p - pos - 3;
                    memcpy(out + o, block, block_n);
                    o += block_n;
                    memcpy(out + o, b + end - pad, pad);
                    o += pad;
                    copied = end;
                }
                if (block) {
                    explicit_bzero(block, block_n);
                    free(block);
                }
            }
        }
        pos = end;
    }
    if (!out) return 0;
    if (*leak >= 0) {
        explicit_bzero(out, o);
        free(out);
        return 0;
    }
    memcpy(out + o, b + copied, n - copied);
    *out_n = o + n - copied;
    return out;
}

/* ---- The write ---- */

/* The bytes to write: `buf` itself, or a copy (in *copy, *out_n bytes, for
 * the caller to wipe and free) with placeholders swapped where the
 * connection is verified for their key; or null to refuse the write, when a
 * placeholder would go anywhere else or the connection is to a refused
 * destination. */
static const void *swapped(SSL *ssl, const void *buf, size_t len, char **copy, size_t *out_n, struct h2plan *plan) {
    *copy = 0;
    *out_n = len;
    plan->track = 0;
    if (!active || !buf || !len) return buf;
    if (!ensure_loaded()) return 0;
    char destination[256];
    destination_of(ssl, destination, sizeof destination);
    struct verdict v[MAX_SWAPS] = {{0}};
    int leak = -1;
    unsigned char *work = (unsigned char *)buf;
    size_t n = len;
    if (is_h2(ssl)) {
        size_t h2n;
        unsigned char *h2 = h2_rewrite(ssl, destination, work, n, &h2n, v, &leak, plan);
        if (h2) {
            work = h2;
            n = h2n;
            *copy = (char *)h2;
        }
    }
    if (leak < 0) {
        /* Placeholders as written: HTTP/1, bodies, uncompressed headers. */
        int changed = 0;
        for (int i = 0; i < swap_count && leak < 0; i++) {
            const struct swap *s = &swaps[i];
            if (!found(s, work, n)) continue;
            int state = decide(ssl, destination, i, v);
            if (state == ELSEWHERE) leak = i;
            if (state != SWAP) continue;
            if (!*copy) {
                if (!(*copy = malloc(n))) break;
                memcpy(*copy, work, n);
                work = (unsigned char *)*copy;
            }
            for (unsigned char *at = work; (at = memmem(at, n - (size_t)(at - work), s->placeholder, s->len)); at += s->len) memcpy(at, v[i].key, s->len);
            swap_base64(work, n, s, v[i].key);
            changed = 1;
        }
        (void)changed;
    }
    for (int i = 0; i < swap_count; i++) {
        if (v[i].key) {
            explicit_bzero(v[i].key, swaps[i].len);
            free(v[i].key);
        }
    }
    if (leak >= 0) {
        wipe(*copy, n);
        *copy = 0;
        plan->track = 0;
        report(&swaps[leak], destination);
        return 0;
    }
    if (tls_blocked(ssl, destination)) {
        wipe(*copy, n);
        *copy = 0;
        plan->track = 0;
        say("refused a connection to", destination);
        return 0;
    }
    if (*copy) {
        /* A retried write may now come from another buffer. */
        REAL(long, SSL_ctrl, (SSL *, int, long, void *));
        if (real_SSL_ctrl) real_SSL_ctrl(ssl, SSL_CTRL_MODE, SSL_MODE_ACCEPT_MOVING_WRITE_BUFFER, 0);
        *out_n = n;
        return *copy;
    }
    return buf;
}

static void wipe(char *copy, size_t len) {
    if (copy) {
        explicit_bzero(copy, len);
        free(copy);
    }
}

int SSL_write(SSL *ssl, const void *buf, int num) {
    REAL(int, SSL_write, (SSL *, const void *, int));
    if (!real_SSL_write) return -1;
    char *copy;
    size_t n;
    struct h2plan plan;
    const void *out = swapped(ssl, buf, num > 0 ? (size_t)num : 0, &copy, &n, &plan);
    if (!out) {
        errno = ECONNREFUSED;
        return -1;
    }
    int r = real_SSL_write(ssl, out, (int)n);
    wipe(copy, n);
    if (r > 0) h2_commit(ssl, &plan);
    /* A rewritten HTTP/2 header can change the length: all of it went, or none. */
    if (r > 0 && n != (size_t)num) return r == (int)n ? num : -1;
    return r;
}

int SSL_write_ex(SSL *ssl, const void *buf, size_t num, size_t *written) {
    REAL(int, SSL_write_ex, (SSL *, const void *, size_t, size_t *));
    if (!real_SSL_write_ex) return 0;
    char *copy;
    size_t n, sent = 0;
    struct h2plan plan;
    const void *out = swapped(ssl, buf, num, &copy, &n, &plan);
    if (!out) {
        if (written) *written = 0;
        errno = ECONNREFUSED;
        return 0;
    }
    int r = real_SSL_write_ex(ssl, out, n, &sent);
    wipe(copy, n);
    if (r == 1) h2_commit(ssl, &plan);
    if (written) *written = r == 1 && n != num ? (sent == n ? num : 0) : sent;
    return r == 1 && n != num && sent != n ? 0 : r;
}

/* ---- Plain sockets ---- */

/* Whether a write on `fd` (to `to`, if given) must be refused: a placeholder
 * in clear text to an internet address. */
static int plain_leak(int fd, const struct sockaddr *to, const void *buf, size_t len) {
    if (!active || talking || !buf || !len) return 0;
    char destination[80] = "";
    int named = 0;
    if (!atomic_load_explicit(&swaps_loaded, memory_order_acquire)) {
        /* Not loaded yet: only an internet socket is worth asking KeyHandoff about. */
        if (to) name_address(to, destination, sizeof destination);
        else peer_of(fd, destination, sizeof destination);
        if (!*destination) return 0;
        named = 1;
        if (!ensure_loaded()) {
            errno = ECONNREFUSED;
            return 1;
        }
    }
    const struct swap *s = placeholder_in(buf, len);
    if (!s) return 0;
    if (!named) {
        if (to) name_address(to, destination, sizeof destination);
        else peer_of(fd, destination, sizeof destination);
    }
    if (!*destination) return 0; /* a pipe, a file, a local socket */
    report(s, destination);
    errno = ECONNREFUSED;
    return 1;
}

ssize_t send(int fd, const void *buf, size_t len, int flags) {
    REAL(ssize_t, send, (int, const void *, size_t, int));
    if (plain_leak(fd, 0, buf, len)) return -1;
    return real_send(fd, buf, len, flags);
}

ssize_t sendto(int fd, const void *buf, size_t len, int flags, const struct sockaddr *to, socklen_t tolen) {
    REAL(ssize_t, sendto, (int, const void *, size_t, int, const struct sockaddr *, socklen_t));
    if (plain_leak(fd, to, buf, len)) return -1;
    return real_sendto(fd, buf, len, flags, to, tolen);
}

ssize_t write(int fd, const void *buf, size_t len) {
    REAL(ssize_t, write, (int, const void *, size_t));
    if (plain_leak(fd, 0, buf, len)) return -1;
    return real_write(fd, buf, len);
}

static int iov_leak(int fd, const struct sockaddr *to, const struct iovec *iov, int count) {
    for (int i = 0; iov && i < count; i++)
        if (plain_leak(fd, to, iov[i].iov_base, iov[i].iov_len)) return 1;
    return 0;
}

ssize_t writev(int fd, const struct iovec *iov, int count) {
    REAL(ssize_t, writev, (int, const struct iovec *, int));
    if (iov_leak(fd, 0, iov, count)) return -1;
    return real_writev(fd, iov, count);
}

ssize_t sendmsg(int fd, const struct msghdr *msg, int flags) {
    REAL(ssize_t, sendmsg, (int, const struct msghdr *, int));
    if (msg && iov_leak(fd, (const struct sockaddr *)msg->msg_name, msg->msg_iov, (int)msg->msg_iovlen)) return -1;
    return real_sendmsg(fd, msg, flags);
}

/* Refused destinations: connections to their addresses, and looking up their names. */
int connect(int fd, const struct sockaddr *to, socklen_t len) {
    REAL(int, connect, (int, const struct sockaddr *, socklen_t));
    if (active && !talking && to && (to->sa_family == AF_INET || to->sa_family == AF_INET6)) {
        if (!ensure_loaded()) {
            errno = ECONNREFUSED;
            return -1;
        }
        char destination[80];
        name_address(to, destination, sizeof destination);
        if (address_blocked(destination)) {
            say("refused a connection to", destination);
            errno = ECONNREFUSED;
            return -1;
        }
    }
    return real_connect(fd, to, len);
}

/* A name that carries a placeholder (a DNS lookup can leak it on its own),
 * as written in any case or encoded: the domain it would reach, past the
 * labels holding it. */
static const struct swap *placeholder_in_name(const char *node, const char **domain) {
    size_t n = strlen(node);
    char *lower = malloc(n + 1);
    if (!lower) return 0;
    for (size_t i = 0; i <= n; i++) lower[i] = node[i] >= 'A' && node[i] <= 'Z' ? (char)(node[i] + 32) : node[i];
    const struct swap *hit = 0;
    for (int i = 0; i < swap_count && !hit; i++) {
        char *ph = malloc(swaps[i].len + 1);
        if (!ph) break;
        for (size_t k = 0; k <= swaps[i].len; k++) {
            char c = k < swaps[i].len ? swaps[i].placeholder[k] : 0;
            ph[k] = c >= 'A' && c <= 'Z' ? (char)(c + 32) : c;
        }
        /* DNS labels hold 63 characters, so a long placeholder may be cut: 24 is plenty to know it. */
        size_t need = swaps[i].len < 24 ? swaps[i].len : 24;
        ph[need] = 0;
        if (strstr(lower, ph) || found(&swaps[i], node, n)) hit = &swaps[i];
        free(ph);
    }
    free(lower);
    if (hit) {
        /* The last two labels: where the lookup ends up. */
        const char *d = node + n;
        int dots = 0;
        while (d > node && dots < 2)
            if (*--d == '.') dots++;
        *domain = dots == 2 ? d + 1 : node;
    }
    return hit;
}

int getaddrinfo(const char *node, const char *service, const struct addrinfo *hints, struct addrinfo **res) {
    REAL(int, getaddrinfo, (const char *, const char *, const struct addrinfo *, struct addrinfo **));
    if (active && !talking && node) {
        if (!ensure_loaded()) return EAI_AGAIN;
        if (is_blocked(node)) {
            say("refused a connection to", node);
            return EAI_NONAME;
        }
        const char *domain = node;
        const struct swap *s = placeholder_in_name(node, &domain);
        if (s) {
            report(s, domain);
            return EAI_NONAME;
        }
    }
    return real_getaddrinfo(node, service, hints, res);
}

/* ---- Keeping the hook in programs this one starts ---- */

/* A pipe holding the token, its read end inherited by the next program and
 * its write end closed, and the KEYHANDOFF_HOOK entry naming it, which the
 * caller frees. The read end, or -1 if no pipe could be made: the program
 * then starts unhooked, and its placeholders fail closed. */
static int token_pipe(char **entry) {
    *entry = 0;
    int p[2];
    if (pipe(p)) return -1;
    ssize_t w;
    do w = write(p[1], token, TOKEN_HEX); while (w < 0 && errno == EINTR);
    close(p[1]);
    size_t size = sizeof ENV_NAME + 1 + 12 + strlen(socket_path) + 1;
    if (w != TOKEN_HEX || !(*entry = malloc(size))) {
        close(p[0]);
        return -1;
    }
    snprintf(*entry, size, "%s=@%d:%s", ENV_NAME, p[0], socket_path);
    return p[0];
}

/* What a program this one starts gets: `envp` without any KEYHANDOFF_HOOK,
 * plus one naming a fresh token pipe, and this library in LD_PRELOAD. */
struct spawn_env {
    char **env;
    char *preload, *entry;
    int fd;
};

static struct spawn_env with_hook(char *const envp[]) {
    struct spawn_env s = { (char **)envp, 0, 0, -1 };
    if (!active) return s;
    Dl_info info;
    const char *self = dladdr((void *)hook_init, &info) ? info.dli_fname : 0;
    size_t n = 0;
    int preload_at = -1;
    for (; envp && envp[n]; n++)
        if (!strncmp(envp[n], "LD_PRELOAD=", 11)) preload_at = (int)n;
    char **out = calloc(n + 3, sizeof *out);
    if (!out) return s;
    size_t k = 0;
    /* Any copy of the token itself (a Node parent sets one for its own
     * hook) stays out of the next program's environment. */
    for (size_t i = 0; i < n; i++)
        if ((int)i != preload_at && strncmp(envp[i], ENV_NAME "=", sizeof ENV_NAME)) out[k++] = envp[i];
    s.fd = token_pipe(&s.entry);
    if (s.entry) out[k++] = s.entry;
    const char *old = preload_at >= 0 ? envp[preload_at] + 11 : "";
    if (self && !strstr(old, self)) {
        size_t size = 12 + strlen(self) + 1 + strlen(old) + 1;
        if ((s.preload = malloc(size))) snprintf(s.preload, size, "LD_PRELOAD=%s%s%s", self, *old ? ":" : "", old);
        if (s.preload) out[k++] = s.preload;
        else if (preload_at >= 0) out[k++] = envp[preload_at];
    } else if (preload_at >= 0) {
        out[k++] = envp[preload_at];
    }
    out[k] = 0;
    s.env = out;
    return s;
}

/* After the program started (the child has its own copy of the pipe) or
 * failed to. */
static void done_with(struct spawn_env *s, char *const envp[]) {
    int saved = errno;
    if (s->env != (char **)envp) free(s->env);
    free(s->preload);
    free(s->entry);
    if (s->fd >= 0) close(s->fd);
    errno = saved;
}

int execve(const char *path, char *const argv[], char *const envp[]) {
    REAL(int, execve, (const char *, char *const[], char *const[]));
    struct spawn_env s = with_hook(envp);
    int r = real_execve(path, argv, s.env);
    done_with(&s, envp);
    return r;
}

int execvpe(const char *file, char *const argv[], char *const envp[]) {
    REAL(int, execvpe, (const char *, char *const[], char *const[]));
    struct spawn_env s = with_hook(envp);
    int r = real_execvpe(file, argv, s.env);
    done_with(&s, envp);
    return r;
}

int execv(const char *path, char *const argv[]) {
    return execve(path, argv, environ);
}

int execvp(const char *file, char *const argv[]) {
    return execvpe(file, argv, environ);
}

int posix_spawn(pid_t *pid, const char *path, const posix_spawn_file_actions_t *actions, const posix_spawnattr_t *attr, char *const argv[],
                char *const envp[]) {
    REAL(int, posix_spawn, (pid_t *, const char *, const posix_spawn_file_actions_t *, const posix_spawnattr_t *, char *const[], char *const[]));
    struct spawn_env s = with_hook(envp);
    int r = real_posix_spawn(pid, path, actions, attr, argv, s.env);
    done_with(&s, envp);
    return r;
}

int posix_spawnp(pid_t *pid, const char *file, const posix_spawn_file_actions_t *actions, const posix_spawnattr_t *attr, char *const argv[],
                 char *const envp[]) {
    REAL(int, posix_spawnp, (pid_t *, const char *, const posix_spawn_file_actions_t *, const posix_spawnattr_t *, char *const[], char *const[]));
    struct spawn_env s = with_hook(envp);
    int r = real_posix_spawnp(pid, file, actions, attr, argv, s.env);
    done_with(&s, envp);
    return r;
}

/* system() and popen() spawn inside libc, out of reach, so the environment
 * names a token pipe for the moment they start. */
int system(const char *command) {
    REAL(int, system, (const char *));
    char *entry = 0;
    int fd = active ? token_pipe(&entry) : -1;
    if (entry) putenv(entry);
    int r = real_system(command);
    if (entry) unsetenv(ENV_NAME);
    free(entry);
    if (fd >= 0) close(fd);
    return r;
}

FILE *popen(const char *command, const char *type) {
    REAL(FILE *, popen, (const char *, const char *));
    char *entry = 0;
    int fd = active ? token_pipe(&entry) : -1;
    if (entry) putenv(entry);
    FILE *r = real_popen(command, type);
    if (entry) unsetenv(ENV_NAME);
    free(entry);
    if (fd >= 0) close(fd);
    return r;
}
