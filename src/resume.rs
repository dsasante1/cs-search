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

    launch(cmd)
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
