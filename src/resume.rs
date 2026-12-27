//! `cs resume <session-id>` — reopen a session in Claude Code.
//!
//! Searching usually ends in wanting to be back inside the conversation, not
//! merely reading it. Claude Code resolves `--resume` relative to the project it
//! is launched from, so the session's own cwd is recovered from the transcript
//! and used as the working directory; resuming from wherever you happened to be
//! standing would silently fail to find the session.

use crate::show;
use std::process::Command;

pub fn run(id: &str) -> i32 {
    // Reached from the picker's alt-enter: tell it the exit status that follows
    // is Claude Code's, not fzf's (see `interactive::RESUME_MARKER_ENV`).
    // Created only if absent (O_EXCL): an existing file is never truncated or
    // opened, a FIFO there cannot block the resume, and a link planted at the
    // path is not followed. The path comes from the environment.
    if let Some(marker) = std::env::var_os(crate::interactive::RESUME_MARKER_ENV) {
        let _ = std::fs::OpenOptions::new().write(true).create_new(true).open(marker);
    }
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
    // The picker's marker is for this resume alone, not for every `cs` Claude
    // Code's tools might run in the session.
    cmd.arg("--resume").arg(full).env_remove(crate::interactive::RESUME_MARKER_ENV);
    if let Some(cwd) = show::session_cwd(path) {
        if std::path::Path::new(&cwd).is_dir() {
            cmd.current_dir(&cwd);
        } else {
            eprintln!("# {cwd} no longer exists; resuming from here instead");
        }
    }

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
