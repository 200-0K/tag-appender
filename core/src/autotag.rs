//! Runs the user's own program on a file. No shell is involved, so a file name is always just a name.

use anyhow::{bail, ensure, Context, Result};
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// Runs `command_line` with the file's path as the last argument. An exit code of 0 is success.
pub fn run(command_line: &str, file: &Path, cancel: &AtomicBool) -> Result<()> {
    let words = split(command_line)?;
    let (program, args) = words.split_first().context("Enter the command to run first.")?;
    let mut child = command(program, args)
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Could not start {program}"))?;

    let output = [collect(child.stdout.take()), collect(child.stderr.take())];
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if cancel.load(Relaxed) {
            stop(&mut child);
            bail!("cancelled");
        }
        thread::sleep(Duration::from_millis(15));
    };
    if status.success() {
        return Ok(());
    }
    // Something the program left running could hold its output open, so do not wait forever.
    let text = output.map(|o| o.recv_timeout(Duration::from_secs(1)).unwrap_or_default());
    let said = if text[1].trim().is_empty() { &text[0] } else { &text[1] };
    let tail: Vec<&str> = said.trim().lines().rev().take(6).collect();
    let tail = tail.into_iter().rev().collect::<Vec<_>>().join("\n");
    bail!("{program} failed ({status}){}{tail}", if tail.is_empty() { "" } else { ": " })
}

fn collect(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<String> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = vec![];
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        let _ = send.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    receive
}

/// Splits like a Windows command line: spaces separate, double quotes group, backslashes are plain.
pub fn split(line: &str) -> Result<Vec<String>> {
    let (mut words, mut word, mut quoted, mut started) = (vec![], String::new(), false, false);
    for c in line.trim().chars() {
        match c {
            '"' => (quoted, started) = (!quoted, true),
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                }
                started = false;
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    ensure!(!quoted, "The command has an opening quote without a closing one.");
    if started {
        words.push(word);
    }
    if let Some(w) = words.iter().find(|w| matches!(w.as_str(), "&&" | "||" | "|" | ">" | ">>" | "&")) {
        bail!("{w} only works in a script. Put these commands in a .bat or .ps1 file and enter that file here.");
    }
    Ok(words)
}

#[cfg(windows)]
fn command(program: &str, args: &[String]) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = if program.to_ascii_lowercase().ends_with(".ps1") {
        let mut shell = Command::new("powershell.exe");
        shell.args(["-NoProfile", "-File", program]);
        shell
    } else {
        Command::new(find_on_path(program))
    };
    command.args(args).creation_flags(CREATE_NO_WINDOW);
    command
}

/// Finds `tool.cmd` and `tool.bat` for `tool`, which Windows itself only does for `.exe`.
#[cfg(windows)]
fn find_on_path(program: &str) -> std::path::PathBuf {
    let plain = Path::new(program);
    if plain.components().count() == 1 && plain.extension().is_none() {
        for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
            for ext in ["exe", "cmd", "bat"] {
                let full = dir.join(program).with_extension(ext);
                if full.is_file() {
                    return full;
                }
            }
        }
    }
    plain.to_owned()
}

/// Stops the program together with anything it started.
#[cfg(windows)]
fn stop(child: &mut Child) {
    use std::os::windows::process::CommandExt;
    let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &child.id().to_string()]).creation_flags(0x0800_0000).output();
    let _ = child.wait();
}

#[cfg(unix)]
fn command(program: &str, args: &[String]) -> Command {
    use std::os::unix::process::CommandExt;
    let mut command = Command::new(program);
    command.args(args).process_group(0);
    command
}

#[cfg(unix)]
fn stop(child: &mut Child) {
    if let Some(group) = rustix::process::Pid::from_raw(child.id() as i32) {
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_windows_paths_and_quotes() {
        assert_eq!(
            split(r#""C:\My Tools\tag.exe" --model "" C:\a\b.txt"#).unwrap(),
            [r"C:\My Tools\tag.exe", "--model", "", r"C:\a\b.txt"]
        );
        assert!(split("\"open").is_err());
        assert!(split("a && b").unwrap_err().to_string().contains(".bat"));
    }

    #[cfg(unix)]
    #[test]
    fn success_is_the_exit_code_and_names_are_never_commands() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("tag.sh");
        std::fs::write(&script, "#!/bin/sh\necho warning >&2\n[ \"$1\" = bad ] && exit 3\nfor f; do :; done\nprintf %s \"$f\" > \"$(dirname \"$0\")/got\"\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let nasty = dir.path().join("$(touch pwned) `x` \"q\" & b.jpg");
        let go = AtomicBool::new(false);
        run(script.to_str().unwrap(), &nasty, &go).unwrap();
        assert_eq!(std::fs::read_to_string(dir.path().join("got")).unwrap(), nasty.to_str().unwrap());
        assert!(!Path::new("pwned").exists());
        let e = run(&format!("{} bad", script.display()), &nasty, &go).unwrap_err().to_string();
        assert!(e.contains('3') && e.contains("warning"), "{e}");
        assert!(run("sleep 60", Path::new("0"), &AtomicBool::new(true)).unwrap_err().to_string().contains("cancelled"));
    }
}
