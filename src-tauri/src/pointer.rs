//! `handoff:Name` pointers. A program sends one line of JSON,
//! `{"names": ["Dialpad"]}`, over the key socket or pipe, and gets one line
//! back: `{"values": {"Dialpad": "…"}}` or `{"error": "…"}`. The loader in
//! `loaders/` reads the pointers in `.env` and sets the variables in its own
//! process, so the values never touch the disk.
//!
//! `keyhandoff run` asks the same way and adds the exact command it will
//! start, `{"names": […], "run": ["/usr/bin/python3", "report.py"]}`. That's
//! believed only from KeyHandoff's own executable: the approval is then for
//! that command, which is what really runs. A key whose servers are known
//! comes back as a placeholder, with `"hook": "<token>"`; the runner keeps
//! the connection open while the program runs, and the run ends when it
//! closes.
//!
//! The TLS hook in that program (`hook/keyhandoff_tls.c`) asks with the
//! token: `{"hook": "<token>"}` gets one `placeholder<TAB>host,host<TAB>ca`
//! line per placeholder, then an empty line, and
//! `{"swap": {"token", "placeholder", "host"}}` gets `ok <key in hex>` or
//! `no <reason>`, only from a process the runner started. `{"hook"}` also
//! lists destinations to refuse, one `!destination` line each, and
//! `{"alert": {"token", "placeholder", "destination"}}` reports a
//! placeholder the hook stopped going somewhere else.

use std::collections::BTreeMap;
use std::io;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::core::Handoff;
use crate::os::{KeyStream, Peer};

const MAX_ASK_BYTES: usize = 16 * 1024;
/// One deadline per frame or reply, unaffected by trickling bytes. Waiting
/// for unlock/approval and the runner's lifetime do not use this deadline.
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_NAMES: usize = 64;
const PREFIX: &str = "handoff:";

#[derive(Deserialize)]
struct Ask {
    #[serde(default)]
    report: bool,
    #[serde(default)]
    mapping: BTreeMap<String, String>,
    review_background: Option<Vec<String>>,
    repeat_names: Option<Vec<String>>,
    #[serde(default)]
    names: Vec<String>,
    /// From `keyhandoff run`: the program, resolved to a full path, and its arguments.
    #[serde(default)]
    run: Option<Vec<String>>,
    /// From `keyhandoff run` when it can preload the TLS hook: placeholders are welcome.
    #[serde(default)]
    placeholders: bool,
    /// From the TLS hook: its run's placeholders.
    #[serde(default)]
    hook: Option<String>,
    /// From the TLS hook: the key behind a placeholder, for a verified host.
    #[serde(default)]
    swap: Option<SwapAsk>,
    /// From the TLS hook: it stopped a placeholder going somewhere else.
    #[serde(default)]
    alert: Option<AlertAsk>,
}

#[derive(Deserialize)]
struct AlertAsk {
    token: String,
    placeholder: String,
    destination: String,
}

#[derive(Deserialize)]
struct SwapAsk {
    token: String,
    placeholder: String,
    host: String,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Reply<'a> {
    Reviewed { reviewed: bool },
    Values {
        values: BTreeMap<&'a str, &'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        hook: Option<&'a str>,
    },
    Error {
        error: String,
    },
}

/// Answer one program's connection.
pub fn serve(handoff: &Handoff, peer: &Peer, mut stream: Box<dyn KeyStream>) {
    let mut ask = read_ask(&mut *stream).ok();
    // Keep names absent on the wire so an older broker or locked job
    // endpoint cannot mistake this for a normal key request.
    let mut repeat = None;
    if let Some(a) = &mut ask {
        if let Some(names) = a.repeat_names.take() {
            if !a.names.is_empty() || !a.report || a.run.is_none() || a.review_background.is_some()
                || a.hook.is_some() || a.alert.is_some() || a.swap.is_some() || a.mapping.is_empty() {
                return refuse(stream, "Invalid repeat request.");
            }
            a.names = names;
            repeat = Some(std::mem::take(&mut a.mapping));
        }
    }
    let mut run = None;
    let jobs = handoff.jobs();
    let audit = ask.as_ref().filter(|a| !a.names.is_empty() || a.review_background.is_some()).map(|a| {
        let report = a.report && a.run.is_some() && is_own_executable(&peer.program);
        let label = if report {
            a.run.as_ref().and_then(|args| args.first()).map(|s| std::path::Path::new(s)).unwrap_or(&peer.program)
        } else { &peer.program };
        let origin = peer.agent.as_deref().or_else(|| peer.unattended_origin()).unwrap_or("Local");
        let job = if report && peer.agent.is_none() && peer.unattended_origin().is_some() {
            a.run.as_ref().and_then(|args| running(peer, args.clone()).ok()).and_then(|job| jobs.task_label(&job))
        } else { None };
        let subject = format!("{} · {} · #{}", origin, job.unwrap_or_else(|| label.file_name().unwrap_or_default().to_string_lossy().into_owned()), peer.pid);
        let names = handoff.known_names(a.review_background.as_ref().unwrap_or(&a.names));
        jobs.record(&subject, "Access requested", &names);
        (subject, names, report, a.review_background.is_some())
    });
    let reply = match ask {
        Some(Ask { hook: Some(token), .. }) => hook_lines(handoff, peer, &token),
        Some(Ask { swap: Some(swap), .. }) => swap_line(handoff, peer, &swap),
        Some(Ask { alert: Some(a), .. }) => match handoff.alert(&a.token, peer, &a.placeholder, &a.destination) {
            Ok(()) => Zeroizing::new(b"ok\n".to_vec()),
            Err(error) => Zeroizing::new(format!("no {error}\n").into_bytes()),
        },
        Some(Ask { review_background: Some(names), run: Some(argv), .. }) if !names.is_empty() && names.len() <= MAX_NAMES => {
            let result = running(peer, argv).and_then(|mut job| {
                if job.pid != 0 {
                    job.agent = crate::os::agent(job.pid);
                }
                handoff.review_background(&job, &names)
            });
            match result {
                Ok(()) => reply(&Reply::Reviewed { reviewed: true }),
                Err(error) => reply(&Reply::Error { error }),
            }
        }
        Some(ask) if !ask.names.is_empty() && ask.names.len() <= MAX_NAMES => answer(handoff, peer, ask.names, ask.run, ask.placeholders, repeat, &mut run),
        _ => reply(&Reply::Error { error: "KeyHandoff couldn't read the request.".into() }),
    };
    let sent = write_reply(&mut *stream, &reply).is_ok();
    let granted = sent && (reply.starts_with(b"{\"values\":") || reply.starts_with(b"{\"reviewed\":true"));
    drop(reply);
    if let Some((subject, names, report, review)) = audit {
        let action = if !sent { "Connection lost" } else if !granted { "Access denied or unavailable" }
            else if review { "Background approval saved" } else if run.is_some() { "Placeholders issued" } else { "Keys issued" };
        jobs.record(&subject, action, &names);
        if granted && report && !review {
            if let Some(token) = run {
                finish(&jobs, &subject, &names, &mut *stream);
                handoff.end_run(&token);
            } else {
                // Waiting for exit must not keep a reference to the unlocked vault.
                std::thread::spawn(move || finish(&jobs, &subject, &names, &mut *stream));
            }
            return
        }
    }
    if let Some(token) = run {
        // A failed reply must not leave an unreachable run alive.
        // Otherwise the run lasts as long as the runner's connection.
        let mut sink = [0u8; 64];
        while sent && matches!(stream.read(&mut sink), Ok(n) if n > 0) {}
        handoff.end_run(&token);
    }
}

fn finish(jobs: &crate::core::Jobs, subject: &str, names: &[String], stream: &mut dyn KeyStream) {
    let mut bytes = [0;4];
    let result = if stream.read_exact(&mut bytes).is_ok() {
        match i32::from_le_bytes(bytes) {
            0 => "Finished · exit 0".to_string(),
            code => format!("Failed · exit {code}"),
        }
    } else { "Outcome unknown · runner disconnected".into() };
    jobs.record(subject, &result, names);
}

/// The locked listener deliberately has no Handoff, Store, master key or
/// fallback to interactive approvals. Only the installed CLI can ask.
pub(crate) fn serve_locked(jobs: &crate::core::Jobs, runner: &Peer, mut stream: Box<dyn KeyStream>) {
    let result = (|| -> Result<_, String> {
        let denied = "No matching overnight access. Review this job in Automations.";
        if runner.pid == 0 || runner.agent.is_some() || crate::os::agent(runner.pid).is_some() { return Err(denied.into()) }
        let ask = read_ask(&mut *stream).map_err(|_| denied)?;
        if ask.repeat_names.is_some() || !ask.report || ask.placeholders || ask.hook.is_some() || ask.swap.is_some() || ask.alert.is_some() ||
            ask.review_background.is_some() || ask.names.is_empty() || ask.names.len() > MAX_NAMES { return Err(denied.into()) }
        let peer = running(runner, ask.run.ok_or(denied)?)?;
        let tasks = crate::core::scheduled(Some(runner.pid))?;
        let (task, secrets) = jobs.locked_values(&peer, &ask.names, &ask.mapping, tasks)?;
        let mut values = BTreeMap::new();
        for (name, secret) in ask.names.iter().zip(&secrets) {
            values.insert(name.as_str(), std::str::from_utf8(secret.expose()).map_err(|_| denied)?);
        }
        let bytes = reply(&Reply::Values { values, hook: None });
        Ok((task, ask.names, bytes))
    })();
    match result {
        Ok((task, names, reply)) => {
            let sent = write_reply(&mut *stream, &reply).is_ok();
            drop(reply);
            let subject = format!("{task} · #{}", runner.pid);
            jobs.record(&subject, if sent { "Keys issued while locked" } else { "Connection lost" }, &names);
            if sent { finish(jobs, &subject, &names, &mut *stream); }
        }
        Err(e) => {
            jobs.record("Locked vault", "Request refused · no verified match", &[]);
            refuse(stream, &e);
        }
    }
}

/// Turn a program away with `error`.
pub fn refuse(mut stream: Box<dyn KeyStream>, error: &str) {
    let _ = write_reply(&mut *stream, &reply(&Reply::Error { error: error.into() }));
}

/// Require a complete newline-terminated frame. A size-limited reader alone
/// can truncate an oversized frame to valid JSON and accidentally release a key.
fn read_ask(stream: &mut dyn KeyStream) -> io::Result<Ask> {
    let deadline = Instant::now() + IO_TIMEOUT;
    let mut frame = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        stream.set_read_timeout(Some(remaining(deadline)?))?;
        let want = chunk.len().min(MAX_ASK_BYTES + 1 - frame.len());
        let n = match stream.read(&mut chunk[..want]) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let end = chunk[..n].iter().position(|&b| b == b'\n').map(|i| i + 1);
        frame.extend_from_slice(&chunk[..end.unwrap_or(n)]);
        if frame.len() > MAX_ASK_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if end.is_some() {
            stream.set_read_timeout(None)?;
            return serde_json::from_slice(&frame).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e));
        }
    }
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() { Err(io::ErrorKind::TimedOut.into()) } else { Ok(left) }
}

fn write_reply(stream: &mut dyn KeyStream, mut bytes: &[u8]) -> io::Result<()> {
    let deadline = Instant::now() + IO_TIMEOUT;
    while !bytes.is_empty() {
        stream.set_write_timeout(Some(remaining(deadline)?))?;
        match stream.write(bytes) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => bytes = &bytes[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    stream.flush()
}

fn hook_lines(handoff: &Handoff, peer: &Peer, token: &str) -> Zeroizing<Vec<u8>> {
    let mut out = Zeroizing::new(Vec::new());
    let (swaps, blocked) = handoff.hook_swaps(token, peer).unwrap_or_default();
    for destination in blocked {
        if !destination.contains(['\t', '\n']) {
            out.extend_from_slice(format!("!{destination}\n").as_bytes());
        }
    }
    for (placeholder, hosts, ca) in swaps {
        let ca = ca.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        if ca.contains(['\t', '\n']) {
            continue;
        }
        out.extend_from_slice(format!("{}\t{}\t{}\n", &*placeholder, hosts.join(","), ca).as_bytes());
    }
    out.push(b'\n');
    out
}

fn swap_line(handoff: &Handoff, peer: &Peer, swap: &SwapAsk) -> Zeroizing<Vec<u8>> {
    match handoff.swap(&swap.token, peer, &swap.placeholder, &swap.host) {
        Ok(secret) => {
            let mut out = Zeroizing::new(Vec::with_capacity(4 + 2 * secret.expose().len()));
            out.extend_from_slice(b"ok ");
            for b in secret.expose() {
                out.extend_from_slice(&[HEX[(b >> 4) as usize], HEX[(b & 15) as usize]]);
            }
            out.push(b'\n');
            out
        }
        Err(error) => Zeroizing::new(format!("no {}\n", error.replace('\n', " ")).into_bytes()),
    }
}

const HEX: &[u8; 16] = b"0123456789abcdef";

/// Values for a loader, or for `keyhandoff run`, which may get placeholders
/// and a hook token (put in `started`).
fn answer(
    handoff: &Handoff,
    peer: &Peer,
    names: Vec<String>,
    run: Option<Vec<String>>,
    placeholders: bool,
    repeat: Option<BTreeMap<String, String>>,
    started: &mut Option<String>,
) -> Zeroizing<Vec<u8>> {
    let ran;
    let from_runner = run.is_some();
    let is_run = from_runner && placeholders;
    let mut asking = peer.clone();
    if asking.pid != 0 {
        asking.agent = crate::os::agent(asking.pid);
    }
    let peer = &asking;
    let peer = match run {
        None => peer,
        Some(argv) => match running(peer, argv) {
            Ok(p) => {
                ran = p;
                &ran
            }
            Err(error) => return reply(&Reply::Error { error }),
        },
    };
    // Accept a bare name or the whole pointer.
    let names: Vec<String> = names.iter().map(|n| n.strip_prefix(PREFIX).unwrap_or(n).trim().to_string()).collect();
    let released = if let Some(mapping) = repeat {
        #[cfg(windows)]
        let runner = asking.desktop_runner();
        #[cfg(not(windows))]
        let runner: Option<crate::os::AgentProcess> = None;
        match runner {
            Some(runner) => handoff.give_repeat(peer, &names, is_run, runner, &mapping),
            None => Err("Cannot verify a foreground Codex Desktop runner. Use run without --repeat for one request.".into()),
        }
    } else if from_runner {
        handoff.give_run(peer, &names, is_run)
    } else {
        handoff.give(peer, &names).map(|secrets| (secrets, None))
    };
    let (secrets, token) = match released {
        Ok(released) => released,
        Err(error) => return reply(&Reply::Error { error }),
    };
    let mut values = BTreeMap::new();
    for (name, secret) in names.iter().zip(&secrets) {
        let Ok(value) = std::str::from_utf8(secret.expose()) else {
            if let Some(token) = &token {
                handoff.end_run(token);
            }
            return reply(&Reply::Error { error: format!("{name} isn't text, so it can't go in an environment variable.") });
        };
        values.insert(name.as_str(), value);
    }
    let out = reply(&Reply::Values { values, hook: token.as_deref() });
    *started = token;
    out
}

/// The program `keyhandoff run` is about to start, in its folder, if the
/// request really comes from KeyHandoff's own executable: the same file, or
/// one with the same contents (an AppImage runs from a new path each time).
fn running(runner: &Peer, argv: Vec<String>) -> Result<Peer, String> {
    if !is_own_executable(&runner.program) {
        return Err("Only keyhandoff run can name the command it starts.".into());
    }
    let Some((program, args)) = argv.split_first() else {
        return Err("keyhandoff run didn't name a command.".into());
    };
    let program = std::path::PathBuf::from(program);
    if !program.is_absolute() {
        return Err("keyhandoff run didn't name a command.".into());
    }
    Ok(Peer {
        pid: runner.pid,
        command: crate::os::display_command(argv.iter().map(String::as_str)),
        program,
        args: args.to_vec(),
        folder: runner.folder.clone(),
        agent: runner.agent.clone(),
    })
}

fn is_own_executable(program: &std::path::Path) -> bool {
    static OWN: std::sync::OnceLock<Option<[u8; 32]>> = std::sync::OnceLock::new();
    let Ok(exe) = std::env::current_exe() else { return false };
    if crate::os::same_file(&exe, program) {
        return true;
    }
    // The console `keyhandoff` command (src/bin/keyhandoff-cli.rs), which
    // Windows terminals use because the app is a GUI program: installed as
    // `bin\keyhandoff.exe` beside the app, or `keyhandoff-cli` in a build folder.
    if let Some(dir) = exe.parent() {
        let exe = std::env::consts::EXE_SUFFIX;
        let cli = [dir.join("bin").join(format!("keyhandoff{exe}")), dir.join(format!("keyhandoff-cli{exe}"))];
        if cli.iter().any(|c| crate::os::same_file(c, program)) {
            return true;
        }
    }
    let own = OWN.get_or_init(|| crate::os::file_hash(&exe));
    own.is_some() && crate::os::file_hash(program) == *own
}

/// One line of JSON, in a buffer big enough that it never reallocates (which
/// would leave copies of a value behind), zeroized when dropped.
fn reply(reply: &Reply) -> Zeroizing<Vec<u8>> {
    let values = match reply {
        Reply::Values { values, .. } => values.iter().map(|(k, v)| 6 * (k.len() + v.len()) + 8).sum(),
        Reply::Error { .. } | Reply::Reviewed { .. } => 0,
    };
    let mut out = Zeroizing::new(Vec::with_capacity(values + 1024));
    serde_json::to_writer(&mut *out, reply).expect("a reply serializes");
    out.push(b'\n');
    out
}
