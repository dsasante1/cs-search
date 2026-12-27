//! `cs resume <session-id>` — reopen a session in Claude Code.
//!
//! Searching usually ends in wanting to be back inside the conversation, not
//! merely reading it. Claude Code resolves `--resume` relative to the project it
//! is launched from, so the session's own cwd is recovered from the transcript
//! and used as the working directory; resuming from wherever you happened to be
//! standing would silently fail to find the session.
//!
//! On Unix this process *becomes* Claude Code (`exec`) rather than starting it
//! as a child. A waiting `cs` around a live session was a second process in the
//! terminal's foreground group: Ctrl-C reaching it while Claude Code was out of
//! raw mode killed the wrapper, and the shell took the terminal back from a
//! session that was still running. With nothing left to kill, the exit status
//! — including a death by signal — is Claude Code's own.

use crate::show;
use std::process::Command;

pub fn run(id: &str) -> i32 {
    resume(id, false)
}

/// From the picker: the session gets the terminal whatever `cs`'s own stdin
/// and stdout were. A picker opened from a launcher (stdin /dev/null) or with
/// its output piped (`cs -i x | tee log`) still drew fzf on /dev/tty; Claude
/// Code inheriting those descriptors would start without a keyboard or draw
/// into the pipe. A `cs resume` run by hand keeps the descriptors it was given.
pub fn run_on_terminal(id: &str) -> i32 {
    resume(id, true)
}

fn resume(id: &str, on_terminal: bool) -> i32 {
    if id.is_empty() {
        eprintln!("cs resume <session-id>");
        return 2;
    }
    let matches = show::resolve(id);
    let Some(path) = matches.first() else {
        eprintln!("no session matching '{id}'");
        return 1;
    };
    if matches.len() > 1 {
        eprintln!("# {} sessions match '{id}', resuming the first", matches.len());
    }
    // --resume wants the full id; search output only carries the first 8 chars.
    let Some(full) = path.file_stem().and_then(|s| s.to_str()) else {
        eprintln!("cannot read a session id from {}", path.display());
        return 1;
    };

    let mut cmd = Command::new("claude");
    cmd.arg("--resume").arg(full);
    if let Some(cwd) = show::session_cwd(path) {
        if std::path::Path::new(&cwd).is_dir() {
            cmd.current_dir(&cwd);
        } else {
            eprintln!("# {cwd} no longer exists; resuming from here instead");
        }
    }

    if on_terminal {
        attach_terminal(&mut cmd);
    }
    launch(cmd)
}

/// Point the command's stdin and stdout at the controlling terminal where
/// they are not one already. Without a terminal to open, nothing changes.
fn attach_terminal(cmd: &mut Command) {
    use std::io::IsTerminal;
    let (stdin, stdout) = (std::io::stdin().is_terminal(), std::io::stdout().is_terminal());
    if stdin && stdout {
        return;
    }
    let Ok(tty) = std::fs::OpenOptions::new().read(true).write(true).open("/dev/tty") else {
        eprintln!("# no terminal to hand to Claude Code; resuming with this process's streams");
        return;
    };
    if !stdin {
        if let Ok(t) = tty.try_clone() {
            cmd.stdin(t);
        }
    }
    if !stdout {
        cmd.stdout(tty);
    }
}

/// Replace this process with `cmd`; returns only if that failed. Anything this
/// process buffered must be flushed before, since `exec` skips destructors.
#[cfg(unix)]
fn launch(mut cmd: Command) -> i32 {
    use std::os::unix::process::CommandExt;
    let e = cmd.exec();
    eprintln!("cs resume needs `claude` on PATH: {e}");
    127
}

#[cfg(not(unix))]
fn launch(mut cmd: Command) -> i32 {
    match cmd.status() {
        Ok(s) => exit_code(s),
        Err(e) => {
            eprintln!("cs resume needs `claude` on PATH: {e}");
            127
        }
    }
}

/// A child's status as an exit code, with a death by signal reported the way
/// shells do (128 + signal) rather than as the success `code()` would imply.
pub fn exit_code(status: std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return 128 + sig;
        }
    }
    status.code().unwrap_or(1)
}
