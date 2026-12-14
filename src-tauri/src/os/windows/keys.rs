//! Programs ask for kept keys over a local named pipe (`pipe.rs`). Windows reports the
//! client's process id; its executable comes from the process, and its
//! working folder from the process parameters in its PEB.

use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::thread;

use ::windows::core::PWSTR;
use ::windows::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
use ::windows::Win32::Foundation::{CloseHandle, HANDLE};
use ::windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use ::windows::Win32::System::Pipes::GetNamedPipeClientProcessId;
use ::windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_BASIC_INFORMATION, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
};

use crate::os::{AgentProcess, Peer, ServeKeys};

const BUFFER: u32 = 64 * 1024;

pub fn pipe(profile: &str) -> String {
    format!("{}-keys", super::instance::pipe(profile))
}

/// Serve programs asking for keys, each connection on its own thread.
pub fn listen_for_keys(profile: &str, serve: ServeKeys) -> Result<(), String> {
    let connections = crate::os::KeyConnections::default();
    super::pipe::serve(&pipe(profile), true, BUFFER, "keys", move |stream| {
        let Some(permit) = connections.enter() else { return };
        let Some((peer, client)) = peer(HANDLE(stream.as_raw_handle())) else { return };
        let serve = serve.clone();
        let _ = thread::Builder::new().name("key-ask".into()).spawn(move || {
            let _permit = permit;
            // Pin the pipe client process object so its PID cannot be recycled mid-request.
            let _client = client;
            serve(peer, Box::new(super::key_stream::KeyPipe::new(stream)));
        });
    })
}

/// The process on the other end of the pipe.
fn peer(pipe: HANDLE) -> Option<(Peer, OwnedHandle)> {
    let mut pid = 0u32;
    // SAFETY: `pipe` is a connected server end.
    unsafe { GetNamedPipeClientProcessId(pipe, &mut pid) }.ok()?;
    // SAFETY: plain process open; closed below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, false, pid) }
        .or_else(|_| unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
        .ok()?;
    let client = unsafe { OwnedHandle::from_raw_handle(process.0) };
    let program = image_path(process);
    let folder = program.as_ref().and_then(|_| current_dir(process));
    let argv = program.as_ref().and_then(|_| parameter_string(process, 0x70)).map(|line| split_command_line(&line)).unwrap_or_default();
    let command = super::super::display_command(argv.iter().map(String::as_str));
    Some((Peer { pid, program: program?, folder, command, args: argv.into_iter().skip(1).collect(), agent: None }, client))
}

/// The AI coding agent among `pid` and the processes that started it, by
/// executable name from one process snapshot. A renamed agent isn't found,
/// so this is a warning; binding approvals to the command is what holds.
/// One look at every process Windows is running: each one's parent and file
/// name, for the shared rules in `os::tree`. Windows gives these in one
/// snapshot rather than per process.
struct Snapshot(std::collections::HashMap<u32, (u32, String)>);

impl Snapshot {
    fn take() -> Self {
        use ::windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
        };
        let mut processes = std::collections::HashMap::new();
        // SAFETY: a process snapshot walk; `entry.dwSize` is set and the handle is closed.
        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Self(processes) };
            let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
            while more {
                let end = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                processes.insert(entry.th32ProcessID, (entry.th32ParentProcessID, String::from_utf16_lossy(&entry.szExeFile[..end])));
                more = Process32NextW(snapshot, &mut entry).is_ok();
            }
            let _ = CloseHandle(snapshot);
        }
        Self(processes)
    }
}

impl super::super::tree::ProcessTable for Snapshot {
    fn parent(&self, pid: u32) -> Option<u32> {
        self.0.get(&pid).map(|p| p.0).filter(|&p| p != 0 && p != pid)
    }
    fn short_name(&self, pid: u32) -> Option<String> {
        self.0.get(&pid).map(|p| p.1.clone())
    }
    fn image(&self, _: u32) -> Option<PathBuf> {
        None
    }
    fn args(&self, _: u32) -> Vec<String> {
        Vec::new()
    }
    fn environ_has(&self, _: u32, _: &[u8]) -> bool {
        false
    }
    fn started(&self, _: u32) -> Option<u64> {
        None
    }
}

pub fn agent(pid: u32) -> Option<String> {
    super::super::tree::agent(&Snapshot::take(), pid)
}

impl Peer {
    pub fn unattended_origin(&self) -> Option<&'static str> {
        use ::windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;

        if self.pid == 0 {
            return None;
        }
        let mut session = 0;
        // The OS reserves session zero for services.
        let service_session = unsafe { ProcessIdToSessionId(self.pid, &mut session) }.is_ok() && session == 0;
        unattended_origin(process_ancestry(self.pid).iter().map(String::as_str), service_session)
    }
}

fn unattended_origin<'a>(
    ancestry: impl IntoIterator<Item = &'a str>,
    service_session: bool,
) -> Option<&'static str> {
    let mut saw_interactive_shell = false;
    let mut generic_service_host = false;

    for name in ancestry {
        if ["taskeng.exe", "taskhostw.exe"]
            .iter()
            .any(|host| name.eq_ignore_ascii_case(host))
        {
            return Some("Windows Task Scheduler");
        }
        if name.eq_ignore_ascii_case("wmiprvse.exe") {
            return Some("Windows Management Instrumentation");
        }
        if ["explorer.exe", "userinit.exe", "winlogon.exe", "sihost.exe"]
            .iter()
            .any(|shell| name.eq_ignore_ascii_case(shell))
        {
            saw_interactive_shell = true;
            continue;
        }
        if !saw_interactive_shell
            && (name.eq_ignore_ascii_case("services.exe")
                || name.eq_ignore_ascii_case("svchost.exe"))
        {
            generic_service_host = true;
        }
    }

    if service_session || generic_service_host {
        Some("a Windows service or scheduled task")
    } else {
        None
    }
}

// In codex_desktop_ancestry_reports_both_agent_and_unattended_origin:
// Replace:
//     assert_eq!(unattended_origin(ancestry, false), Some("a Windows service or scheduled task"));
// With:

#[test]
fn affirmative_unattended_evidence_wins_over_desktop_shell_ancestors() {
    let desktop_chain = [
        "pwsh.exe",
        "codex.exe",
        "ChatGPT.exe",
        "ChatGPT.exe",
        "sihost.exe",
        "svchost.exe",
        "services.exe",
    ];
    assert_eq!(
        unattended_origin(desktop_chain, true),
        Some("a Windows service or scheduled task")
    );

    let scheduler_behind_sihost = [
        "pwsh.exe",
        "codex.exe",
        "ChatGPT.exe",
        "sihost.exe",
        "taskhostw.exe",
        "svchost.exe",
        "services.exe",
    ];
    assert_eq!(
        unattended_origin(scheduler_behind_sihost, false),
        Some("Windows Task Scheduler")
    );

    let scheduler_behind_explorer = ["cmd.exe", "explorer.exe", "TaskEng.exe"];
    assert_eq!(
        unattended_origin(scheduler_behind_explorer, false),
        Some("Windows Task Scheduler")
    );

    let wmi_behind_sihost = ["pwsh.exe", "sihost.exe", "WmiPrvSE.exe"];
    assert_eq!(
        unattended_origin(wmi_behind_sihost, false),
        Some("Windows Management Instrumentation")
    );
}

fn process_ancestry(pid: u32) -> Vec<String> {
    use super::super::tree::ProcessTable;
    let snapshot = Snapshot::take();
    let mut ancestry = Vec::new();
    let mut at = Some(pid);
    while let Some(pid) = at.filter(|_| ancestry.len() < 64) {
        let Some(name) = snapshot.short_name(pid) else { break };
        ancestry.push(name);
        at = snapshot.parent(pid);
    }
    ancestry
}

#[cfg(test)]
#[test]
fn unattended_launches_are_distinguished_from_the_interactive_shell() {
    assert_eq!(unattended_origin(["cmd.exe", "TaskEng.exe", "svchost.exe"], false), Some("Windows Task Scheduler"));
    assert_eq!(unattended_origin(["cmd.exe", "WmiPrvSE.exe"], false), Some("Windows Management Instrumentation"));
    assert!(unattended_origin(["cmd.exe", "svchost.exe"], false).is_some());
    assert!(unattended_origin(["cmd.exe"], true).is_some());
    assert_eq!(unattended_origin(["cmd.exe", "explorer.exe", "svchost.exe"], false), None);
}

#[cfg(test)]
#[test]
fn codex_desktop_ancestry_reports_agent_without_unattended_origin() {
    // Interactive ancestry captured in AUTH-01.
    let ancestry = [
        "pwsh.exe",
        "codex.exe",
        "ChatGPT.exe",
        "ChatGPT.exe",
        "sihost.exe",
        "svchost.exe",
        "services.exe",
    ];
    let snapshot = Snapshot(
        ancestry
            .iter()
            .enumerate()
            .map(|(index, name)| (index as u32 + 1, (index as u32 + 2, (*name).to_owned())))
            .collect(),
    );
    let argv = ["codex.exe".to_owned(), "app-server".to_owned()];

    assert_eq!(super::super::tree::agent(&snapshot, 1).as_deref(), Some("Codex"));
    assert!(!is_dedicated_cli("codex.exe", &argv));
    assert_eq!(unattended_origin(ancestry, false), None);
}

fn is_dedicated_cli(name: &str, argv: &[String]) -> bool {
    argv.len() == 1 || (name.eq_ignore_ascii_case("codex.exe") && argv.get(1).is_some_and(|arg| arg == "exec"))
}

/// Kept here rather than in `os::tree`: on Windows each process stays open
/// for the whole check (so its pid can't be reused mid-walk) and the image
/// must be a console program, read from its PE header.
///
/// Identify a dedicated interactive CLI process. A desktop host or app-server
/// can multiplex chats in one process and cannot establish this scope.
pub fn agent_session(mut pid: u32, expected: &str) -> Option<AgentProcess> {
    use ::windows::Win32::Foundation::FILETIME;
    use ::windows::Win32::System::Threading::GetProcessTimes;

    let mut child_birth = u64::MAX;
    for _ in 0..64 {
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ;
        let handle = unsafe { OpenProcess(access, false, pid) }.ok()?;
        // Keep this process object alive throughout all queries on this link.
        let _owned = unsafe { OwnedHandle::from_raw_handle(handle.0) };
        let (mut birth, mut exit, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe { GetProcessTimes(handle, &mut birth, &mut exit, &mut kernel, &mut user) }.ok()?;
        let birth = (u64::from(birth.dwHighDateTime) << 32) | u64::from(birth.dwLowDateTime);
        if birth >= child_birth || exit.dwLowDateTime != 0 || exit.dwHighDateTime != 0 {
            return None;
        }
        let image = image_path(handle)?;
        let name = image.file_name()?.to_str()?;
        if let Some(agent) = super::super::agent_named(name) {
            if agent != expected || !(name.eq_ignore_ascii_case("codex.exe") || name.eq_ignore_ascii_case("claude.exe")) {
                return None;
            }
            let argv = split_command_line(&parameter_string(handle, 0x70)?);
            // A bare interactive CLI or a single Codex exec job. Other modes
            // (including app-server and Desktop helpers) stay request-only.
            if !is_dedicated_cli(name, &argv) || !console_image(&image)? {
                return None;
            }
            return Some(AgentProcess { pid, created: birth, image });
        }
        let info = process_info(handle)?;
        child_birth = birth;
        pid = info.InheritedFromUniqueProcessId.try_into().ok()?;
    }
    None
}

fn console_image(path: &std::path::Path) -> Option<bool> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    // PE header offset, followed by signature, COFF header and optional header.
    file.seek(SeekFrom::Start(0x3c)).ok()?;
    let mut offset = [0; 4];
    file.read_exact(&mut offset).ok()?;
    file.seek(SeekFrom::Start(u32::from_le_bytes(offset).into())).ok()?;
    let mut header = [0; 94];
    file.read_exact(&mut header).ok()?;
    Some(&header[..4] == b"PE\0\0" && u16::from_le_bytes([header[92], header[93]]) == 3)
}

pub fn descends_from(pid: u32, ancestor: u32) -> bool {
    super::super::tree::descends_from(&Snapshot::take(), pid, ancestor)
}

/// Connect to a running KeyHandoff's key pipe, as `keyhandoff run` does.
pub fn connect_keys(profile: &str) -> std::io::Result<Box<dyn crate::os::KeyStream>> {
    let pipe = std::fs::OpenOptions::new().read(true).write(true).open(pipe(profile))?;
    Ok(Box::new(super::key_stream::KeyPipe::new(pipe)))
}

fn image_path(process: HANDLE) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32 * 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` holds `len` units; on success `len` is the length written.
    unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}

/// `RTL_USER_PROCESS_PARAMETERS.CurrentDirectory`. A 32-bit process or one we
/// can't read gives `None`.
fn current_dir(process: HANDLE) -> Option<PathBuf> {
    let path = parameter_string(process, 0x38)?;
    // Always ends in a backslash; keep it only for a drive root.
    let path = if path.len() > 3 { path.trim_end_matches('\\') } else { &path };
    Some(long_path(path))
}

/// The long form of `path`: a folder reached through a short 8.3 name
/// (`C:\Users\SPENCE~1`) is the same folder, so it must look the same to
/// approvals. Unchanged if Windows can't expand it.
fn long_path(path: &str) -> PathBuf {
    use ::windows::core::HSTRING;
    use ::windows::Win32::Storage::FileSystem::GetLongPathNameW;
    let short = HSTRING::from(path);
    let mut buf = vec![0u16; 32 * 1024];
    // SAFETY: `buf` is writable for its length; the return is the length written.
    let len = unsafe { GetLongPathNameW(&short, Some(&mut buf)) } as usize;
    if len == 0 || len >= buf.len() {
        return PathBuf::from(path);
    }
    PathBuf::from(String::from_utf16_lossy(&buf[..len]))
}

/// Windows quoting, enough for display: spaces split, double quotes group.
fn split_command_line(line: &str) -> Vec<String> {
    let (mut args, mut arg, mut quoted) = (Vec::new(), String::new(), false);
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            ' ' | '\t' if !quoted => {
                if !arg.is_empty() {
                    args.push(std::mem::take(&mut arg));
                }
            }
            c => arg.push(c),
        }
    }
    if !arg.is_empty() {
        args.push(arg);
    }
    args
}

fn process_info(process: HANDLE) -> Option<PROCESS_BASIC_INFORMATION> {
    // SAFETY: all-zero is a valid PROCESS_BASIC_INFORMATION (null pointers, zero fields).
    let mut info: PROCESS_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<PROCESS_BASIC_INFORMATION>() as u32;
    // SAFETY: `info` is `size` bytes.
    let status = unsafe { NtQueryInformationProcess(process, ProcessBasicInformation, (&raw mut info).cast(), size, std::ptr::null_mut()) };
    if status.is_err() {
        return None;
    }
    Some(info)
}

/// A UNICODE_STRING inside the process parameters, at its x64 offset.
#[cfg(target_pointer_width = "64")]
fn parameter_string(process: HANDLE, offset: usize) -> Option<String> {
    let info = process_info(process)?;
    let params: usize = read(process, info.PebBaseAddress as usize + 0x20)?;
    let bytes: u16 = read(process, params + offset)?;
    let buffer: usize = read(process, params + offset + 8)?;
    let mut units = vec![0u16; usize::from(bytes) / 2];
    read_into(process, buffer, &mut units)?;
    String::from_utf16(&units).ok()
}

#[cfg(not(target_pointer_width = "64"))]
fn parameter_string(_process: HANDLE, _offset: usize) -> Option<String> {
    None
}

fn read<T: Copy + Default>(process: HANDLE, at: usize) -> Option<T> {
    let mut value = T::default();
    read_into(process, at, std::slice::from_mut(&mut value))?;
    Some(value)
}

fn read_into<T>(process: HANDLE, at: usize, out: &mut [T]) -> Option<()> {
    let size = std::mem::size_of_val(out);
    let mut got = 0usize;
    // SAFETY: `out` is `size` writable bytes; the read is checked by the OS.
    unsafe { ReadProcessMemory(process, at as *const c_void, out.as_mut_ptr().cast(), size, Some(&mut got)) }.ok()?;
    (got == size).then_some(())
}
