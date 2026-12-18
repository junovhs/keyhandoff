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
    fn args(&self, pid: u32) -> Vec<String> {
        let Some(process) = open_process(pid) else { return Vec::new() };
        parameter_string(HANDLE(process.as_raw_handle()), 0x70)
            .map(|line| split_command_line(&line)).unwrap_or_default()
    }
    fn environ_has(&self, pid: u32, entry: &[u8]) -> bool {
        open_process(pid).is_some_and(|process| environment_marker(HANDLE(process.as_raw_handle()), entry))
    }
    fn started(&self, _: u32) -> Option<u64> {
        None
    }
}

fn open_process(pid: u32) -> Option<OwnedHandle> {
    // SAFETY: transfer the fresh process handle to exactly one owner.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, false, pid) }.ok()?;
    Some(unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

#[cfg(target_pointer_width = "64")]
fn environment_marker(process: HANDLE, entry: &[u8]) -> bool {
    environment(process).is_some_and(|block| has_marker(&block, entry))
}

#[cfg(target_pointer_width = "64")]
fn environment(process: HANDLE) -> Option<zeroize::Zeroizing<Vec<u16>>> {
    // x64 RTL_USER_PROCESS_PARAMETERS.Environment and EnvironmentSize.
    let info = process_info(process)?;
    let params = read::<usize>(process, info.PebBaseAddress as usize + 0x20)?;
    let address = read::<usize>(process, params.checked_add(0x80)?)?;
    let bytes = read::<usize>(process, params.checked_add(0x3f0)?)?;
    if bytes == 0 || bytes > 256 * 1024 || bytes % 2 != 0 {
        return None;
    }
    let mut block = zeroize::Zeroizing::new(vec![0u16; bytes / 2]);
    read_into(process, address, &mut block[..])?;
    Some(block)
}

#[cfg(not(target_pointer_width = "64"))]
fn environment(_: HANDLE) -> Option<zeroize::Zeroizing<Vec<u16>>> { None }

fn claude_session(block: &[u16]) -> Option<[u8; 32]> {
    use sha2::{Digest, Sha256};
    let key = b"CLAUDE_CODE_SESSION_ID=";
    let mut matches = block.split(|&c| c == 0).filter_map(|field| {
        let (name, id) = field.split_at_checked(key.len())?;
        has_marker(name, key).then_some(id)
    });
    let id = matches.next()?;
    if matches.next().is_some() || id.len() != 36 || !id.iter().enumerate().all(|(i, &unit)| {
        if matches!(i, 8 | 13 | 18 | 23) { unit == 45 } else { unit < 128 && (unit as u8).is_ascii_hexdigit() }
    }) { return None; }
    let mut hash = Sha256::new();
    for &unit in id { hash.update(unit.to_le_bytes()); }
    Some(hash.finalize().into())
}

fn has_marker(block: &[u16], entry: &[u8]) -> bool {
    block.split(|&unit| unit == 0).any(|field| {
        field.len() == entry.len() && field.iter().zip(entry).all(|(&a, b)| a <= 127 && (a as u8).eq_ignore_ascii_case(b))
    })
}

#[cfg(not(target_pointer_width = "64"))]
fn environment_marker(_: HANDLE, _: &[u8]) -> bool {
    false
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
    // Use synthetic IDs outside the aligned Windows process ID space.
    let snapshot = Snapshot(
        ancestry
            .iter()
            .enumerate()
            .map(|(index, name)| (index as u32 * 4 + 1, (index as u32 * 4 + 5, (*name).to_owned())))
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
pub fn agent_session(pid: u32, expected: &str) -> Option<AgentProcess> {
    walk_session(pid, expected, false).map(|(process, _)| process)
}

impl Peer {
    /// Shared desktop and utility hosts are never the grant's process.
    pub(crate) fn desktop_runner(&self) -> Option<crate::os::DesktopRunner> {
        let agent = self.agent.as_deref()?;
        if !matches!(agent, "Codex" | "Claude Code") || self.unattended_origin().is_some()
            || self.args.first()?.as_str() != "run" || !self.args.iter().skip(1).take_while(|s| *s != "--").any(|s| s == "--repeat") {
            return None;
        }
        let (runner, hint) = walk_session(self.pid, agent, true)?;
        if agent == "Codex" && runner.image != self.program { return None; }
        Some((runner, hint))
    }
}

fn desktop_host(argv: &[String]) -> bool {
    let mut args = argv.iter().skip(1);
    loop {
        match args.next().map(String::as_str) {
            Some("-c" | "--config") if args.next().is_some() => continue,
            Some("app-server") => return true,
            _ => return false,
        }
    }
}

#[test]
fn dedicated_repeat_accepts_only_the_desktop_subcommand() {
    let host = |line: &str| desktop_host(&split_command_line(line));
    assert!(host("codex.exe -c fixture=true app-server --analytics-default-enabled"));
    assert!(host("codex.exe app-server"));
    assert!(!host("codex.exe exec app-server"));
    assert!(!host("codex.exe -c app-server"));
    assert!(!host("codex.exe"));
}

// Check the package identity on the pinned utility and desktop handles.
// A process named Claude.exe or a path in a lookalike directory is insufficient.
fn claude_package(process: HANDLE) -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetPackageFamilyName(process: HANDLE, size: *mut u32, name: *mut u16) -> i32;
    }
    let mut name = [0u16; 128];
    let mut size = name.len() as u32;
    // SAFETY: the live process is pinned and size includes the terminating NUL.
    let status = unsafe { GetPackageFamilyName(process, &mut size, name.as_mut_ptr()) };
    status == 0 && name.get(..size as usize).is_some_and(|n| n.iter().copied().eq("Claude_pzs8sxrjxfjjc\0".encode_utf16()))
}

fn claude_worker(argv: &[String]) -> bool {
    let mode = |flag: &str| {
        let mut flags = argv.iter().enumerate().filter(|(_, a)| *a == flag);
        let Some((i, _)) = flags.next() else { return false };
        flags.next().is_none() && argv.get(i + 1).is_some_and(|a| a == "stream-json")
    };
    mode("--input-format") && mode("--output-format") && !argv.iter().any(|a| matches!(a.as_str(),
        "--fork-session" | "--background" | "--schedule" | "--scheduled" | "--" ))
}

#[test]
fn claude_repeat_requires_a_worker_and_unambiguous_session() {
    let flags = "claude.exe --input-format stream-json --output-format stream-json";
    assert!(claude_worker(&split_command_line(flags)));
    for suffix in [" --fork-session", " --background", " --input-format text", " --schedule"] {
        assert!(!claude_worker(&split_command_line(&format!("{flags}{suffix}"))));
    }
    assert!(!claude_worker(&split_command_line("claude.exe")));
    assert!(!claude_worker(&split_command_line("claude.exe --type=utility")));
    let digest = |env: &str| claude_session(&env.encode_utf16().collect::<Vec<_>>());
    let field = "CLAUDE_CODE_SESSION_ID=12345678-1234-1234-1234-123456789abc\0";
    assert!(digest(field).is_some());
    assert!(digest(&field.repeat(2)).is_none());
    assert!(digest("CLAUDECODE=1\0").is_none());
    assert!(digest("CLAUDE_CODE_SESSION_ID=oops\0").is_none());
    assert_ne!(digest(field), digest(&field.replace("abc", "def")));
}

struct ClaudeLaunch {
    process: AgentProcess,
    argv: Vec<String>,
    id: Option<[u8; 32]>,
    console: bool,
    packaged: bool,
}

// The app and NodeService are shared. Neither can be the grant's process.
// An inherited ID can only narrow the verified worker, even after /clear.
fn claude_runner(chain: &[ClaudeLaunch]) -> Option<crate::os::DesktopRunner> {
    let [client, shell, worker, utility, app] = chain else { return None };
    let shell_name = shell.process.image.file_name()?.to_str()?;
    if client.argv.get(1)?.as_str() != "run" || !client.argv.iter().skip(2).take_while(|a| *a != "--").any(|a| a == "--repeat")
        || !["bash.exe", "powershell.exe", "pwsh.exe"].iter().any(|n| shell_name.eq_ignore_ascii_case(n))
        || client.id? != shell.id?
        || !worker.process.image.file_name()?.eq_ignore_ascii_case("claude.exe")
        || !worker.process.image.components().any(|c| c.as_os_str().eq_ignore_ascii_case("claude-code"))
        || !worker.console || !claude_worker(&worker.argv)
        || !utility.packaged || !app.packaged || utility.process.image != app.process.image
        || !app.process.image.file_name()?.eq_ignore_ascii_case("claude.exe")
        || !utility.argv.iter().any(|a| a == "--type=utility")
        || !utility.argv.iter().any(|a| a == "--utility-sub-type=node.mojom.NodeService")
        || app.argv.iter().any(|a| a.starts_with("--type")) {
        return None;
    }
    Some((worker.process.clone(), client.id))
}

#[test]
fn claude_repeat_pins_only_the_worker_in_a_complete_desktop_chain() {
    let launch = |pid: u32, image: &str, args: &str| ClaudeLaunch {
        process: AgentProcess { pid, created: 100 - u64::from(pid), image: image.into() },
        argv: split_command_line(args), id: (pid <= 2).then_some([3; 32]),
        console: pid == 3, packaged: pid >= 4,
    };
    let mut chain = [
        launch(1, "bin/keyhandoff.exe", "keyhandoff.exe run --repeat -- python demo.py"),
        launch(2, "bash.exe", "bash.exe -c fixture"),
        launch(3, "claude-code/v/bin/claude.exe", "claude.exe --input-format stream-json --output-format stream-json"),
        launch(4, "app/Claude.exe", "Claude.exe --type=utility --utility-sub-type=node.mojom.NodeService"),
        launch(5, "app/Claude.exe", "Claude.exe"),
    ];
    assert_eq!(claude_runner(&chain).unwrap().0.pid, 3);
    assert!(claude_runner(&chain[..4]).is_none());
    chain[1].process.image = "pwsh.exe".into();
    assert_eq!(claude_runner(&chain).unwrap().0.pid, 3);
    chain[4].packaged = false;
    assert!(claude_runner(&chain).is_none());
    chain[4].packaged = true;
    chain[1].id = Some([4; 32]);
    assert!(claude_runner(&chain).is_none());
    chain[1].id = chain[0].id;
    let run = std::mem::replace(&mut chain[0].argv, split_command_line("python.exe demo.py"));
    assert!(claude_runner(&chain).is_none());
    chain[0].argv = run;
    chain[1].process.image = "python.exe".into();
    assert!(claude_runner(&chain).is_none());
}

fn walk_session(mut pid: u32, expected: &str, desktop: bool) -> Option<crate::os::DesktopRunner> {
    use ::windows::Win32::Foundation::FILETIME;
    use ::windows::Win32::System::Threading::GetProcessTimes;

    let mut pinned = Vec::new();
    let mut child_birth = u64::MAX;
    let mut runner = None;
    let mut session_id = 0;
    let mut chain = Vec::new();
    for depth in 0..64 {
        let owned = open_process(pid)?;
        let handle = HANDLE(owned.as_raw_handle());
        pinned.push(owned);
        let (mut birth, mut exit, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe { GetProcessTimes(handle, &mut birth, &mut exit, &mut kernel, &mut user) }.ok()?;
        let birth = (u64::from(birth.dwHighDateTime) << 32) | u64::from(birth.dwLowDateTime);
        if birth > child_birth || exit.dwLowDateTime != 0 || exit.dwHighDateTime != 0 {
            return None;
        }
        let image = image_path(handle)?;
        let name = image.file_name()?.to_str()?;
        let argv = split_command_line(&parameter_string(handle, 0x70)?);
        if argv.is_empty() {
            return None;
        }
        if desktop {
            use ::windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
            let mut session = 0;
            unsafe { ProcessIdToSessionId(pid, &mut session) }.ok()?;
            if session == 0 || (depth > 0 && session != session_id) {
                return None;
            }
            session_id = session;
            let powershell = name.eq_ignore_ascii_case("pwsh.exe") || name.eq_ignore_ascii_case("powershell.exe");
            match (expected, depth) {
                ("Codex", 0) => runner = Some(AgentProcess { pid, created: birth, image }),
                ("Codex", 1) if powershell => (),
                ("Codex", 2) if name.eq_ignore_ascii_case("codex.exe") && desktop_host(&argv) => (),
                ("Codex", 3) if name.eq_ignore_ascii_case("ChatGPT.exe") => return Some((runner?, None)),
                ("Claude Code", 0..=4) => {
                    let process = AgentProcess { pid, created: birth, image };
                    let id = if depth <= 1 { Some(claude_session(&environment(handle)?)?) } else { None };
                    let console = depth == 2 && console_image(&process.image)?;
                    let packaged = depth >= 3 && claude_package(handle);
                    chain.push(ClaudeLaunch { process, argv, id, console, packaged });
                    if depth == 4 { return claude_runner(&chain); }
                }
                _ => return None,
            }
            child_birth = birth;
            pid = process_info(handle)?.InheritedFromUniqueProcessId.try_into().ok()?;
            continue;
        }
        if let Some(agent) = super::super::agent_named(name) {
            if agent != expected || !(name.eq_ignore_ascii_case("codex.exe") || name.eq_ignore_ascii_case("claude.exe")) {
                return None;
            }
            if !std::path::Path::new(&argv[0]).file_stem()?.to_str()?.eq_ignore_ascii_case(image.file_stem()?.to_str()?) {
                return None;
            }
            // A bare interactive CLI or a single Codex exec job. Other modes
            // (including app-server and Desktop helpers) stay request-only.
            if !is_dedicated_cli(name, &argv) || !console_image(&image)? {
                return None;
            }
            return Some((AgentProcess { pid, created: birth, image }, None));
        }
        if argv.iter().take(2).any(|arg| super::super::tree::agent_argument(arg).is_some()) {
            return None;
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

/// Keep empty arguments and escaped quotes. Dropping either can make a
/// non-interactive invocation look like a bare CLI.
fn split_command_line(line: &str) -> Vec<String> {
    use ::windows::core::HSTRING;
    use ::windows::Win32::Foundation::{LocalFree, HLOCAL};
    use ::windows::Win32::UI::Shell::CommandLineToArgvW;
    if line.is_empty() || line.contains('\0') {
        return Vec::new();
    }
    let mut count = 0;
    // SAFETY: Windows owns one allocation containing count terminated strings.
    unsafe {
        let argv = CommandLineToArgvW(&HSTRING::from(line), &mut count);
        if argv.is_null() {
            return Vec::new();
        }
        let args = std::slice::from_raw_parts(argv, count as usize)
            .iter().map(|arg| arg.to_string()).collect::<Result<Vec<_>, _>>();
        let _ = LocalFree(Some(HLOCAL(argv.cast())));
        args.unwrap_or_default()
    }
}

#[test]
fn windows_agent_arguments_preserve_host_and_mode() {
    let args = split_command_line(r#""C:\Program Files\node.exe" "C:\Agent Tools\@openai\codex\bin\codex.js" "" "a\"b""#);
    assert_eq!(args.len(), 4);
    assert_eq!(super::super::tree::agent_argument(&args[1]).as_deref(), Some("Codex"));
    assert_eq!(&args[2..], ["", "a\"b"]);
    assert!(!is_dedicated_cli("codex.exe", &split_command_line(r#"codex.exe """#)));
    assert!(is_dedicated_cli("codex.exe", &split_command_line(r#""C:\Agent Tools\codex.exe""#)));
    for (env, found) in [("X=1\0claudecode=1\0\0", true), ("XCLAUDECODE=1\0CLAUDECODE=10\0\0", false)] {
        assert_eq!(has_marker(&env.encode_utf16().collect::<Vec<_>>(), b"CLAUDECODE=1"), found);
    }
}

#[cfg(all(test, target_pointer_width = "64"))]
#[test]
fn windows_agent_marker_is_read_from_a_disposable_child() {
    const CHILD: &str = "KEYHANDOFF_MARKER_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let process = open_process(std::process::id()).unwrap();
        let handle = HANDLE(process.as_raw_handle());
        assert!(environment_marker(handle, b"CLAUDECODE=1"));
        assert!(!environment_marker(handle, b"CLAUDECODE=10"));
        return;
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "os::windows::keys::windows_agent_marker_is_read_from_a_disposable_child"])
        .env(CHILD, "1").env("CLAUDECODE", "1").status().unwrap();
    assert!(status.success());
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

/// Run the test executable directly from a dedicated desktop terminal.
/// No broker, vault, profiles, or keys involved.
#[test]
#[ignore = "requires a foreground Codex Desktop TTY"]
fn dedicated_repeat_console() {
    use std::io::IsTerminal;
    assert!(std::io::stdin().is_terminal() && std::io::stderr().is_terminal());
    let pid = std::process::id();
    let who = walk_session(pid, "Codex", true).expect("desktop chain");
    assert_eq!(who.0.pid, pid);
    assert_eq!(agent(pid).as_deref(), Some("Codex"));
    assert!(crate::run::rerun(0).unwrap());
}
