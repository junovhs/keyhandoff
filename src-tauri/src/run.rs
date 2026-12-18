//! `keyhandoff run -- python report.py`: start any program with the keys its
//! `handoff:` pointers name, without changing its code. Pointers come from
//! the environment and `.env`, like the loaders. The running app is asked
//! over the key socket or pipe for the exact command, so the approval covers
//! that command and the files it names, nothing else.
//!
//! A key whose servers are known reaches the program as a placeholder. On
//! Linux the runner preloads KeyHandoff's TLS hook (`hook/keyhandoff_tls.c`,
//! built into this executable), which swaps the key in only inside a TLS
//! connection verified as one of those servers, and has Node.js load
//! `hook/keyhandoff_node.cjs`, since Node brings its own TLS. The runner keeps its
//! connection to KeyHandoff open while the program runs; closing it ends the
//! run, and the placeholders stop working.
//!
//! The program's stdout and stderr go through a [`Masker`] on their way to
//! the terminal, for it and everything it starts, so a key it prints shows
//! as `[KeyHandoff: Stripe hidden]`. Writes to files or the network aren't
//! covered.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;
use zeroize::Zeroizing;

use crate::mask::Masker;

const PREFIX: &str = "handoff:";
const USAGE: &str = "Usage: keyhandoff run [--review-background | --repeat] [--profile NAME] [--env FILE] -- COMMAND [ARGS...]";

/// Where a run's output goes; tests capture it.
pub type Out = Box<dyn Write + Send>;

#[derive(Debug, PartialEq, Eq)]
struct Options {
    review: bool,
    repeat: bool,
    profile: String,
    env_file: Option<PathBuf>,
    command: Vec<String>,
}

#[derive(Deserialize)]
struct Reply {
    #[serde(default)]
    reviewed: bool,
    #[serde(default)]
    values: BTreeMap<String, String>,
    /// The token the TLS hook asks with, when a value is a placeholder.
    hook: Option<String>,
    error: Option<String>,
}

/// `keyhandoff run …` from a terminal; returns the exit code.
pub fn main(args: &[String]) -> i32 {
    match options(args) {
        Ok(options) => match launch(&options) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("keyhandoff: {error}");
                1
            }
        },
        Err(error) => {
            eprintln!("{error}");
            2
        }
    }
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        review: false,
        repeat: false,
        profile: std::env::var("KEYHANDOFF_PROFILE").unwrap_or_else(|_| "default".into()),
        env_file: None,
        command: Vec::new(),
    };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--repeat" => options.repeat = true,
            "--review-background" => options.review = true,
            "--profile" => options.profile = args.next().ok_or(USAGE)?.clone(),
            "--env" => options.env_file = Some(args.next().ok_or(USAGE)?.into()),
            "--" => break,
            "-h" | "--help" => return Err(USAGE.into()),
            _ => {
                options.command.push(arg.clone());
                break;
            }
        }
    }
    options.command.extend(args.cloned());
    if options.command.is_empty() || options.repeat && options.review {
        return Err(USAGE.into());
    }
    Ok(options)
}

fn launch(options: &Options) -> Result<i32, String> {
    let execute = |fixed| execute_once(options, Box::new(std::io::stdout()), Box::new(std::io::stderr()), true, fixed);
    if !options.repeat {
        return execute(None);
    }
    use std::io::IsTerminal;
    // Claude Desktop launches a new command for each run. No control
    // channel or input loop. The broker verifies the worker independently.
    if crate::os::SUPPORTS_DESKTOP_REPEAT && crate::os::agent(std::process::id()).as_deref() == Some("Claude Code") {
        return execute(Some(&fixed_command(options)?));
    }
    if !crate::os::SUPPORTS_DESKTOP_REPEAT || !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
        return Err("--repeat requires a Windows Codex Desktop terminal or a verified Claude Desktop Code worker.".into());
    }
    let fixed = fixed_command(options)?;
    loop {
        let code = execute(Some(&fixed))?;
        if !rerun(code)? {
            return Ok(code);
        }
    }
}

// A different challenge after each exit rejects prequeued lines. This is
// input hygiene only. The broker authenticates the process on every run.
pub(crate) fn rerun(code: i32) -> Result<bool, String> {
    use rand_core::{OsRng, RngCore};
    let expected = format!("run {:016x}", OsRng.next_u64());
    eprintln!("KeyHandoff: exit {code}. Send {expected} followed by Enter to rerun, or quit to stop.");
    let mut input = String::new();
    std::io::stdin().lock().take(32).read_line(&mut input).map_err(|e| e.to_string())?;
    Ok(input == format!("{expected}\n") || input == format!("{expected}\r\n"))
}

#[derive(PartialEq)]
struct FixedCommand {
    folder: PathBuf,
    program: PathBuf,
    executable_hash: [u8; 32],
    script: PathBuf,
    mapping: BTreeMap<String, String>,
}

fn fixed_command(options: &Options) -> Result<FixedCommand, String> {
    let usage = "Use keyhandoff run --repeat -- python script.py (one script, no flags or extra arguments).";
    let [name, script] = options.command.as_slice() else { return Err(usage.into()) };
    let program = find_program(name).and_then(|p| p.canonicalize().ok()).ok_or(usage)?;
    let script = Path::new(script).canonicalize().map_err(|_| usage)?;
    if !matches!(program.file_name().and_then(|n| n.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("python.exe" | "python3.exe"))
        || !script.is_file() || script.extension().is_none_or(|ext| !ext.eq_ignore_ascii_case("py")) {
        return Err(usage.into());
    }
    let mapping = pointers(options.env_file.as_deref().unwrap_or(Path::new(".env")), options.env_file.is_some())?;
    if mapping.is_empty() {
        return Err("No handoff pointers found. Nothing ran.".into());
    }
    Ok(FixedCommand {
        folder: Path::new(".").canonicalize().map_err(|e| e.to_string())?,
        executable_hash: crate::os::file_hash(&program).ok_or("Cannot verify Python.")?,
        program, script, mapping,
    })
}

#[cfg(test)]
fn run(options: &Options, out: Out, err: Out, quiet_signals: bool) -> Result<i32, String> {
    execute_once(options, out, err, quiet_signals, None)
}

/// Ask for the keys, start the command with them and mask its output.
/// `quiet_signals`: leave Ctrl+C to the program, as a terminal run should.
fn execute_once(options: &Options, mut out: Out, err: Out, quiet_signals: bool, fixed: Option<&FixedCommand>) -> Result<i32, String> {
    // Keep the verified executable from being overwritten or replaced
    // while consent is pending and through CreateProcess.
    let _image = fixed.map(|original| crate::os::pin_executable(&original.program))
        .transpose().map_err(|_| "Cannot pin this Python executable.")?;
    let check = || {
        if let Some(original) = fixed {
            if fixed_command(options)? != *original {
                return Err("The command, folder or key mapping changed. Start a new runner.".to_string());
            }
        }
        Ok(())
    };
    let (program, args, pointers) = if let Some(original) = fixed {
        check()?;
        (original.program.clone(), vec![original.script.to_str().ok_or("Invalid script path.")?.to_owned()], original.mapping.clone())
    } else {
        let program = find_program(&options.command[0]).ok_or_else(|| format!("{} isn't a program KeyHandoff can find.", options.command[0]))?;
        (program, options.command[1..].to_vec(), pointers(options.env_file.as_deref().unwrap_or(Path::new(".env")), options.env_file.is_some())?)
    };
    let mut env: Vec<(String, Zeroizing<String>)> = Vec::new();
    let mut keys: Vec<(String, Zeroizing<String>)> = Vec::new();
    // Held open while the program runs: closing it ends the run.
    let mut _run = None;
    if options.review && pointers.is_empty() {
        return Err("No handoff pointers found. Check the folder and environment file. Nothing ran.".into());
    }
    if !pointers.is_empty() {
        let mut names: Vec<&str> = pointers.values().map(String::as_str).collect();
        names.sort();
        names.dedup();
        let mut argv = vec![program.to_string_lossy().into_owned()];
        argv.extend(args.iter().cloned());
        let placeholders = crate::os::hooked(&program);
        #[cfg(test)]
        let placeholders = placeholders || std::env::var_os("KEYHANDOFF_TEST_PROXY_PORT").is_some();
        let (mut reply, conn) = ask(&options.profile, &names, &argv, placeholders, options.review, &pointers, fixed.is_some())?;
        if options.review {
            if !reply.reviewed || !reply.values.is_empty() || reply.hook.is_some() {
                return Err("Background approval was not confirmed. Update the KeyHandoff desktop app and try again.".into());
            }
            writeln!(out, "Background access saved. Nothing ran. Keep KeyHandoff open and unlocked for the job.").map_err(|e| e.to_string())?;
            return Ok(0);
        }
        for (var, name) in &pointers {
            let value = reply.values.get(name).ok_or_else(|| format!("KeyHandoff didn't send {name}."))?;
            env.push((var.clone(), Zeroizing::new(value.clone())));
        }
        for (name, value) in std::mem::take(&mut reply.values) {
            keys.push((name, Zeroizing::new(value)));
        }
        if let Some(token) = reply.hook {
            env.extend(crate::os::hook_env(&options.profile, &token)?);
        }
        _run = Some(conn);
    }

    check()?;
    let mut child = Command::new(&program)
        .args(&args)
        .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .stdin(if fixed.is_some() { Stdio::null() } else { Stdio::inherit() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("couldn't start {}: {e}", options.command[0]))?;
    drop(env);
    if quiet_signals && fixed.is_none() {
        crate::os::ignore_interrupts();
    }
    let masker = || Masker::new(keys.iter().map(|(name, value)| (name.as_str(), value.as_bytes())));
    let stdout = pump(child.stdout.take().expect("piped"), out, masker());
    let stderr = pump(child.stderr.take().expect("piped"), err, masker());
    drop(keys);
    let status = child.wait().map_err(|e| e.to_string())?;
    let delivered = [stdout.join(), stderr.join()].into_iter().all(|r| matches!(r, Ok(Ok(()))));
    let child_code = crate::os::exit_code(status);
    let code = if !delivered && child_code == 0 { 1 } else { child_code };
    if let Some(mut conn) = _run {
        // No command output or environment values cross this channel.
        let _ = conn.write_all(&code.to_le_bytes());
    }
    if !delivered && child_code == 0 {
        return Err("The command finished but its output could not be delivered. Check the destination before retrying.".into());
    }
    Ok(code)
}

/// Copy `from` to `to` through `masker`, on its own thread.
fn pump(mut from: impl Read + Send + 'static, mut to: Out, mut masker: Masker) -> std::thread::JoinHandle<std::io::Result<()>> {
    std::thread::spawn(move || {
        let mut buf = Zeroizing::new(vec![0u8; 64 * 1024]);
        loop {
            match from.read(&mut buf) {
                Ok(0) => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
                Ok(n) => {
                    to.write_all(&masker.push(&buf[..n]))?;
                    to.flush()?;
                }
            }
        }
        to.write_all(&masker.finish())?;
        to.flush()
    })
}

/// Ask the running app for `names`, naming the command that will get them.
/// Returns the reply and the connection, which a run with placeholders holds.
/// `placeholders`: the program can take placeholders, because the hook for it is loaded.
fn ask(profile: &str, names: &[&str], argv: &[String], placeholders: bool, review: bool, mapping: &BTreeMap<String, String>, repeat: bool) -> Result<(Reply, Box<dyn crate::os::KeyStream>), String> {
    let mut conn = crate::os::connect_keys(profile).map_err(|_| "KeyHandoff isn't running. Open it and try again.".to_string())?;
    // Older servers reject a request without "names" instead of releasing keys.
    let request = if repeat {
        serde_json::json!({ "repeat_names": names, "run": argv, "placeholders": placeholders, "mapping": mapping, "report": true })
    } else if review {
        serde_json::json!({ "review_background": names, "run": argv })
    } else {
        serde_json::json!({ "names": names, "run": argv, "placeholders": placeholders, "mapping": mapping, "report": true })
    };
    let mut message = serde_json::to_vec(&request).map_err(|e| e.to_string())?;
    message.push(b'\n');
    conn.write_all(&message).map_err(|e| e.to_string())?;
    let mut line = Zeroizing::new(String::new());
    BufReader::new(&mut *conn).read_line(&mut line).map_err(|_| "KeyHandoff closed the connection.".to_string())?;
    let reply: Reply = serde_json::from_str(&line).map_err(|_| "KeyHandoff sent something unreadable.".to_string())?;
    match reply.error {
        Some(error) => Err(error),
        None => Ok((reply, conn)),
    }
}

/// Variables whose value is a `handoff:` pointer, from the environment and
/// the .env file, mapped to the key names. A variable already set to a real
/// value is left alone, as the loaders do.
pub(crate) fn pointers(env_file: &Path, required: bool) -> Result<BTreeMap<String, String>, String> {
    let text = match std::fs::read_to_string(env_file) {
        Ok(text) => Zeroizing::new(text),
        Err(e) if !required && e.kind() == std::io::ErrorKind::NotFound => Zeroizing::new(String::new()),
        Err(_) => return Err("Could not read the environment file. Check its path, permissions and UTF-8 encoding. Nothing ran.".into()),
    };
    let mut pointers: BTreeMap<String, String> = std::env::vars_os()
        .filter_map(|(var, value)| Some((var.into_string().ok()?, value.to_str()?.strip_prefix(PREFIX)?.trim().to_string())))
        .collect();
    for entry in crate::envfile::assignments(&text)? {
        if let Some(name) = entry.value.strip_prefix(PREFIX) {
            if std::env::var_os(&entry.var).is_none() {
                pointers.insert(entry.var, name.trim().to_string());
            }
        }
    }
    if pointers.values().any(String::is_empty) { return Err("A handoff pointer has no key name. Nothing ran.".into()); }
    Ok(pointers)
}

/// The full path of `name`: as given when it has a folder in it, else the
/// first match on `PATH` (with `PATHEXT` on Windows). Links aren't followed,
/// so the prompt shows `python3` as you typed it.
pub(crate) fn find_program(name: &str) -> Option<PathBuf> {
    let given = Path::new(name);
    if given.components().count() > 1 {
        return std::path::absolute(given).ok().filter(|p| crate::os::is_program(p));
    }
    let exts = crate::os::program_suffixes();
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .flat_map(|dir| exts.iter().map(move |ext| dir.join(format!("{name}{ext}"))))
        .find(|p| crate::os::is_program(p))
        .and_then(|p| std::path::absolute(p).ok())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn explicit_files_and_conflicts_fail_before_launch() {
        let file = std::env::temp_dir().join(format!("kh-file-check-{}", std::process::id()));
        assert!(pointers(&file, true).is_err());
        assert!(pointers(&file, false).is_ok());
        assert!(pointers(&std::env::temp_dir(), true).is_err());
        std::fs::write(&file, [0xff]).unwrap();
        assert!(pointers(&file, true).is_err());
        for tail in ["", "ordinary"] {
            std::fs::write(&file, format!("KH_AUDIT=handoff:One\nKH_AUDIT={tail}")).unwrap();
            assert!(pointers(&file, true).is_err());
        }
        std::fs::write(&file, "KH_AUDIT=\"handoff:One\" # note").unwrap();
        assert_eq!(pointers(&file, true).unwrap()["KH_AUDIT"], "One");
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn output_errors_reach_the_runner() {
        struct Full(bool);
        impl Write for Full {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                if self.0 { Ok(bytes.len()) } else { Err(std::io::Error::other("full")) }
            }
            fn flush(&mut self) -> std::io::Result<()> { Err(std::io::Error::other("flush")) }
        }
        for flush in [false, true] {
            let worker = pump(&b"sample"[..], Box::new(Full(flush)), Masker::new(std::iter::empty()));
            assert!(worker.join().unwrap().is_err());
        }
    }

    #[test]
    #[cfg(windows)]
    fn failed_delivery_cannot_report_success() {
        struct Full;
        impl Write for Full {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> { Err(std::io::Error::from_raw_os_error(112)) }
            fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
        }
        let file = std::env::temp_dir().join(format!("kh-output-{}", std::process::id()));
        std::fs::write(&file, "").unwrap();
        let mut opts = options(&["--env".into(), file.to_string_lossy().into_owned(), "--".into(),
            std::env::var("COMSPEC").unwrap(), "/d".into(), "/c".into(), "echo sample".into()]).unwrap();
        for stderr in [false, true] {
            opts.command[3] = if stderr { "echo sample 1>&2" } else { "echo sample" }.into();
            let (out, err): (Out, Out) = if stderr { (Box::new(std::io::sink()), Box::new(Full)) }
                else { (Box::new(Full), Box::new(std::io::sink())) };
            assert!(run(&opts, out, err, false).unwrap_err().contains("output"));
        }
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn process_pointer_wins_over_dotenv() {
        // Isolate the environment from tests running in parallel.
        if let Some(path) = std::env::var_os("KH_TEST_PRECEDENCE_FILE") {
            let selected = pointers(Path::new(&path), true).unwrap();
            assert_eq!(selected["KEY"], "EnvKey");
            assert_eq!(selected["FILE_ONLY"], "Fallback");
            return;
        }
        let dir = std::env::temp_dir().join(format!("kh-precedence-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join(".env");
        std::fs::write(&file, "KEY=handoff:DotEnvKey\nFILE_ONLY=handoff:Fallback").unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("process_pointer_wins_over_dotenv")
            .env("KH_TEST_PRECEDENCE_FILE", &file)
            .env("KEY", "handoff:EnvKey")
            .env_remove("FILE_ONLY")
            .status().unwrap();
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
        assert!(status.success());
    }

    #[test]
    fn options_take_the_command_after_the_flags() {
        let args = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        let o = options(&args("--profile work -- python3 -c pass")).unwrap();
        assert_eq!((o.profile.as_str(), o.command.join(" ")), ("work", "python3 -c pass".into()));
        assert_eq!(options(&args("node app.js --profile x")).unwrap().command, args("node app.js --profile x"));
        assert!(options(&args("--profile")).is_err());
    }

    /// PAR-10: when the Node.js hook can't get its list of destinations to
    /// refuse, it refuses plain sends instead of letting them through.
    #[test]
    fn the_node_hook_refuses_plain_sends_when_keyhandoff_cant_answer() {
        use std::io::Read;
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let got = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            let mut buf = Vec::new();
            let _ = s.read_to_end(&mut buf);
            buf
        });
        let nowhere = if cfg!(windows) {
            format!(r"\\.\pipe\keyhandoff-test-nowhere-{port}")
        } else {
            std::env::temp_dir().join(format!("keyhandoff-test-nowhere-{port}")).display().to_string()
        };
        let hook = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("hook/keyhandoff_node.cjs");
        let script = format!(
            "const s = require('node:net').connect({port}, '127.0.0.1', () => s.write('secret-ish', (e) => console.log(e ? 'refused' : 'sent')));\
             s.on('error', () => {{}}); s.on('close', () => console.log('closed'));"
        );
        let out = std::process::Command::new("node")
            .arg("--require")
            .arg(&hook)
            .arg("-e")
            .arg(&script)
            .env("KEYHANDOFF_HOOK", format!("{}:{nowhere}", "0".repeat(64)))
            .output()
            .expect("node");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("refused"), "the send went through: {stdout} {}", String::from_utf8_lossy(&out.stderr));
        assert!(got.join().unwrap().is_empty(), "the server got bytes");
    }

    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<u8>>>);
    impl Write for Capture {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[cfg(windows)]
    pub(crate) fn repeat_edits(folder: &Path, profile: String) {
        let env = folder.join(".env");
        let script = folder.join("demo.py");
        std::fs::write(&env, "KH_DEMO=handoff:Demo\n").unwrap();
        std::fs::write(&script, "pass").unwrap();
        let opts = Options {
            profile, env_file: Some(env.clone()), review: false, repeat: true,
            command: vec!["python".into(), script.to_str().unwrap().into()],
        };
        let fixed = fixed_command(&opts).unwrap();
        for edit in 0..100 {
            let body = format!("import os, sys\nassert sys.stdin.read() == ''\nprint(os.environ['KH_DEMO'])\nprint('edit-{edit}')");
            std::fs::write(&script, body).unwrap();
            let capture = Capture::default();
            let code = execute_once(&opts, Box::new(capture.clone()), Box::new(capture.clone()), false, Some(&fixed)).unwrap();
            assert_eq!(code, 0);
            let text = capture.0.lock().unwrap();
            let text = String::from_utf8_lossy(&text);
            assert!(text.contains(&format!("edit-{edit}")));
            assert!(!text.contains("synthetic-repeat-value"));
        }
        std::fs::write(&env, "OTHER=handoff:Demo\n").unwrap();
        assert!(execute_once(&opts, Box::new(std::io::sink()), Box::new(std::io::sink()), false, Some(&fixed)).unwrap_err().contains("changed"));
    }

    /// Not a test on its own: the end-to-end tests start this test binary
    /// again with `KEYHANDOFF_TEST_RUN` set, so the runner is KeyHandoff's
    /// own executable and has its own parent chain, as `keyhandoff run` has.
    /// It runs the command and writes the output, then the exit code.
    #[test]
    fn runner_entry() {
        let Ok(spec) = std::env::var("KEYHANDOFF_TEST_RUN") else { return };
        let spec: Vec<String> = serde_json::from_str(&spec).unwrap();
        let (profile, out_path, command) = (&spec[0], PathBuf::from(&spec[1]), spec[2..].to_vec());
        let out = Capture::default();
        let options = Options { profile: profile.clone(), ..options(&command).unwrap() };
        let code = match run(&options, Box::new(out.clone()), Box::new(out.clone()), false) {
            Ok(code) => code,
            Err(error) => {
                out.clone().write_all(format!("keyhandoff: {error}\n").as_bytes()).unwrap();
                1
            }
        };
        std::fs::write(&out_path, &*out.0.lock().unwrap()).unwrap();
        // The parent treats the existence of .code as the completion signal.
        // Publish it only after the entire exit code has been written and closed.
        let pending = out_path.with_extension("code.tmp");
        std::fs::write(&pending, code.to_string()).unwrap();
        std::fs::rename(pending, out_path.with_extension("code")).unwrap();
    }

    /// Start `keyhandoff run` (this binary, as above) in `folder`, detached
    /// so it isn't a child of whatever started the tests, under `wrapper`
    /// (a shell to stand in for an agent) if given. Returns where its output
    /// and exit code will be.
    pub(crate) fn start(folder: &Path, profile: &str, command: &[&str], wrapper: Option<&Path>) -> PathBuf {
        start_with_env(folder, profile, command, wrapper, &[])
    }

    pub(crate) fn start_with_env(folder: &Path, profile: &str, command: &[&str], wrapper: Option<&Path>, env: &[(&str, &str)]) -> PathBuf {
        let out = folder.join(format!("run-{}.out", rand_core::RngCore::next_u32(&mut rand_core::OsRng)));
        let mut spec = vec![profile.to_string(), out.display().to_string()];
        spec.extend(command.iter().map(|s| s.to_string()));
        let me = std::env::current_exe().unwrap();
        #[cfg(windows)]
        {
            // No wrapper shells on Windows: the runner starts straight from here.
            assert!(wrapper.is_none(), "wrappers are Unix-only");
            std::process::Command::new(&me)
                .args(["run::tests::runner_entry", "--exact", "-q"])
                .current_dir(folder)
                .env("KEYHANDOFF_TEST_RUN", serde_json::to_string(&spec).unwrap())
                .envs(env.iter().copied())
                .env_remove("CLAUDECODE")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            return out;
        }
        #[cfg(unix)]
        {
            let runner = format!("'{}' run::tests::runner_entry --exact -q >/dev/null 2>&1", me.display());
            // `; true` keeps the wrapper shell alive as the runner's parent.
            let shell = wrapper.map(Path::to_path_buf).unwrap_or_else(|| "/bin/sh".into());
            let script = format!("{runner}; true");
            let mut detach = if has_setsid() {
                let mut c = std::process::Command::new("setsid");
                c.args(["-f", &shell.display().to_string(), "-c", &script]);
                c
            } else {
                // No setsid command (macOS): the same tree from a shell in a
                // new session that starts the wrapper in the background and
                // exits, so the wrapper is left to launchd, as `setsid -f` does.
                let mut c = std::process::Command::new("/bin/sh");
                c.args(["-c", "\"$0\" -c \"$1\" </dev/null &", &shell.display().to_string(), &script]);
                use std::os::unix::process::CommandExt;
                // SAFETY: setsid is async-signal-safe.
                unsafe {
                    c.pre_exec(|| {
                        libc::setsid();
                        Ok(())
                    });
                }
                c
            };
            detach
                .current_dir(folder)
                .env("KEYHANDOFF_TEST_RUN", serde_json::to_string(&spec).unwrap())
                .envs(env.iter().copied())
                .env_remove("CLAUDECODE")
                .stdin(Stdio::null())
                .status()
                .unwrap();
            out
        }
    }

    /// Whether the `setsid` command is here (util-linux; macOS has none).
    #[cfg(unix)]
    fn has_setsid() -> bool {
        std::process::Command::new("setsid").arg("--version").output().is_ok()
    }

    /// The output and exit code of a run [`start`]ed, once it's done.
    pub(crate) fn finished(out: &Path) -> (String, i32) {
        let code = out.with_extension("code");
        for _ in 0..3000 {
            if let Ok(code) = std::fs::read_to_string(&code) {
                return (std::fs::read_to_string(out).unwrap(), code.parse().unwrap());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("keyhandoff run didn't finish");
    }
}
