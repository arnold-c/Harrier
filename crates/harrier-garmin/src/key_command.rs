//! Getting the key from a command the user gives, such as a password
//! manager's (`pass-cli item view pass://…`, `op read op://…`): it runs
//! through the shell, with no input, and must print the key alone.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::{Error, Result};

/// How long the command may take: long enough to answer a password
/// manager's prompt, such as Touch ID.
const TIMEOUT: Duration = Duration::from_secs(60);

/// Folders package managers put commands in, which apps opened from the
/// Finder do not have on their `PATH`.
const EXTRA_PATH: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

/// The key `command` prints.
pub fn run(command: &str) -> Result<String> {
    run_within(command, TIMEOUT)
}

/// The shell running `command`.
#[cfg(unix)]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("/bin/sh");
    shell.arg("-c").arg(command);
    shell
}

#[cfg(windows)]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("cmd");
    shell.arg("/C").arg(command);
    shell
}

/// `PATH` with [`EXTRA_PATH`] after it.
fn path() -> String {
    let current = std::env::var("PATH").unwrap_or_default();
    std::iter::once(current.as_str())
        .chain(EXTRA_PATH)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(":")
}

/// The last line the command wrote to its errors, to say why it failed.
fn last_line(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let line = text.lines().map(str::trim).rfind(|l| !l.is_empty())?;
    Some(line.chars().take(200).collect())
}

fn run_within(command: &str, timeout: Duration) -> Result<String> {
    let failed = |why: String| Error::KeyCommand(why);
    let mut child = shell(command)
        .env("PATH", path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| failed(format!("could not start it: {e}")))?;
    let drain = |mut pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            bytes
        })
    };
    let out = drain(Box::new(child.stdout.take().expect("piped")));
    let err = drain(Box::new(child.stderr.take().expect("piped")));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failed(format!(
                    "it gave no key within {} seconds",
                    timeout.as_secs()
                )));
            }
            Err(e) => return Err(failed(e.to_string())),
        }
    };
    let out = out.join().unwrap_or_default();
    let err = err.join().unwrap_or_default();
    if !status.success() {
        let why = last_line(&err).map_or(String::new(), |l| format!(": {l}"));
        return Err(failed(format!("it exited with {status}{why}")));
    }
    let key = String::from_utf8(out)
        .map_err(|_| failed("it printed something other than text".into()))?
        .trim()
        .to_string();
    match key.lines().count() {
        0 => Err(failed("it printed nothing".into())),
        1 => Ok(key),
        _ => Err(failed(
            "it printed more than one line; have it print the key alone".into(),
        )),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn takes_the_one_line_the_command_prints() {
        assert_eq!(run("printf ' KEY\\n'").unwrap(), "KEY");
        assert_eq!(
            run("echo \"$PATH\" | grep -q /opt/homebrew/bin && echo found").unwrap(),
            "found"
        );
    }

    #[test]
    fn says_why_a_command_gave_no_key() {
        let why = |command: &str| match run_within(command, Duration::from_secs(5)) {
            Err(Error::KeyCommand(why)) => why,
            other => panic!("{other:?}"),
        };
        let e = why("echo 'not logged in' >&2; echo more >&2; exit 3");
        assert!(e.contains('3') && e.ends_with(": more"), "{e}");
        assert_eq!(why("true"), "it printed nothing");
        assert!(why("printf 'a\\nb\\n'").contains("more than one line"));
        assert!(why("read line").contains("exited"), "no input to wait for");
        let slow = run_within("sleep 5", Duration::from_millis(200)).unwrap_err();
        assert!(slow.to_string().contains("no key within"), "{slow}");
    }
}
