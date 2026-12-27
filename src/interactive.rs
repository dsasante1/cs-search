//! `cs -i` — the picker, and on a terminal the default way results are shown.
//!
//! fzf is used as a front-end for the search rather than as a filter over its
//! results: `--disabled` stops fzf matching on the query itself, and a
//! `change:reload` binding re-runs `cs` instead. Typing therefore searches the
//! whole corpus again rather than narrowing a list frozen at launch, which is
//! what made the old picker a dead end whenever the first pattern was wrong.
//!
//! Filters are keys rather than flags you have to quit and retype, held in a
//! state file between the processes fzf spawns — see `picker`.
//!
//! Release archives carry their own fzf beside the binary, and that copy is
//! preferred over whatever `PATH` holds: the bindings need fzf 0.40 (for
//! `transform-header`), and the packaged fzf on still-supported distributions
//! (Ubuntu 22.04's 0.29, Debian 12's 0.38) is older than that, so "fzf is
//! installed" was not the same as "the picker works".

use crate::cli::Opts;
use crate::output::Row;
use crate::{picker, show};
use regex::Regex;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `None` means no fzf could run the picker — none found, all too old, or the
/// one started failed by itself (it has printed why); the caller decides
/// whether that is an error (`-i` was asked for) or a reason to print results
/// instead. After alt-enter, `Some` carries the resumed session's status.
pub fn run(rows: &[Row], opts: &Opts, re: &Regex) -> Option<i32> {
    let exe =
        std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "cs".into());
    let state = picker::state_path();
    picker::save(&state, opts);

    let args = fzf_args(&exe, &state, opts);
    let candidates = fzf_candidates(std::env::current_exe().ok().as_deref());
    let resumed = PathBuf::from(format!("{}.resumed", state.display()));
    // A marker left by an earlier process with this pid — killed while Claude
    // Code ran — must not make this run's fzf failure look like a resume.
    let _ = std::fs::remove_file(&resumed);
    let spawned = usable_fzf(&candidates).and_then(|fzf| {
        Command::new(fzf)
            .args(&args)
            .env(RESUME_MARKER_ENV, &resumed)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .ok()
    });
    let Some(mut child) = spawned else {
        let _ = std::fs::remove_file(&state);
        return None;
    };

    if let Some(mut stdin) = child.stdin.take() {
        let mut buf: Vec<u8> = Vec::new();
        picker::render_rows(&mut buf, rows, Some(re));
        let _ = stdin.write_all(&buf);
    }

    let out = child.wait_with_output();
    let _ = std::fs::remove_file(&state);
    let became_resume = std::fs::remove_file(&resumed).is_ok();
    let Ok(out) = out else { return Some(1) };
    if became_resume {
        // fzf was replaced by `cs resume`; its status is the session's.
        return Some(crate::resume::exit_code(out.status));
    }
    if fzf_failed(out.status.code()) {
        // fzf has printed why; the caller falls back as if there were no fzf.
        return None;
    }

    // --print-query puts the final query first, so the transcript is opened
    // highlighting what the user last typed, not what they originally ran.
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines();
    let query = lines.next().unwrap_or("").to_owned();
    let Some(sid) = lines.next().and_then(|l| l.split('\t').next()).map(str::trim) else {
        return Some(0);
    };
    if sid.is_empty() {
        return Some(0);
    }

    let jump = show::pattern(&query);
    Some(show::run_with(
        sid,
        &show::ShowOpts { highlight: jump.clone(), at: jump, pager: true, ..Default::default() },
    ))
}

fn fzf_args(exe: &str, state: &Path, opts: &Opts) -> Vec<String> {
    let e = quote(exe);
    let s = quote(&state.display().to_string());
    let rows = format!("{e} __rows {s} {{q}}");
    let header = format!("{e} __header {s} {{q}}");
    // Every filter key does the same three things: change the state, re-run the
    // search against it, and redraw the header so the change is visible.
    let key = |field: &str, arg: &str| {
        format!("execute-silent({e} __toggle {s} {field} {arg})+reload({rows})+transform-header({header})")
    };

    vec![
        "--ansi".into(),
        "--no-sort".into(),
        "--reverse".into(),
        "--height=90%".into(),
        "--delimiter=\t".into(),
        "--with-nth=3..".into(),
        // fzf must not filter: the query belongs to cs.
        "--disabled".into(),
        "--print-query".into(),
        "--prompt=cs > ".into(),
        format!("--query={}", opts.pattern),
        format!("--header={}", picker::header(state, &opts.pattern)),
        format!("--preview={e} show {{1}} --color --no-pager --highlight {{q}} --at {{q}}"),
        // A transcript is mostly code and JSON, which wraps badly in a narrow
        // column; the bottom split trades visible rows for full-width lines.
        if opts.preview == "bottom" {
            "--preview-window=bottom:50%:wrap".into()
        } else {
            "--preview-window=right:55%:wrap".into()
        },
        format!("--bind=change:reload({rows})+transform-header({header})"),
        format!("--bind=alt-t:{}", key("tools", "")),
        format!("--bind=alt-h:{}", key("thinking", "")),
        format!("--bind=alt-s:{}", key("sub", "")),
        format!("--bind=alt-r:{}", key("role", "")),
        format!("--bind=alt-x:{}", key("thread", "")),
        // {2} is the hidden project column of the highlighted row.
        format!("--bind=alt-p:{}", key("project", "{2}")),
        format!("--bind=alt-c:{}", key("clear", "")),
        // `become` replaces fzf with Claude Code, so the session takes over the
        // terminal cleanly instead of running underneath a live picker. It
        // inherits fzf's stdout, which is this process's capture pipe, so the
        // terminal is handed over explicitly or Claude Code draws into the pipe.
        format!("--bind=alt-enter:become({e} resume {{1}} </dev/tty >/dev/tty)"),
    ]
}

/// fzf runs bindings through a shell, so anything we interpolate has to survive
/// it. fzf quotes its own `{...}` placeholders; these are the parts we supply.
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The fzfs to try, in order: the one beside `exe` if one was shipped there,
/// then plain `fzf` for a `PATH` lookup. The path is resolved first because the
/// installer links `~/.local/bin/cs` to the directory the archive was unpacked
/// into, and macOS reports the executable as invoked rather than following that
/// link — the sibling of the link is the wrong directory.
fn fzf_candidates(exe: Option<&Path>) -> Vec<PathBuf> {
    let name = format!("fzf{}", std::env::consts::EXE_SUFFIX);
    let bundled = exe
        .and_then(|e| std::fs::canonicalize(e).ok())
        .and_then(|e| e.parent().map(|d| d.join(&name)))
        .filter(|f| f.is_file());
    bundled.into_iter().chain([PathBuf::from(name)]).collect()
}

/// Set on fzf's environment, and so inherited by `cs resume` when alt-enter
/// `become`s it: resume touches this path, which is how the picker tells
/// Claude Code's exit status apart from fzf's own once `become` has run.
pub const RESUME_MARKER_ENV: &str = "CS_PICKER_RESUMED";

/// Whether fzf itself failed — its error exit, 2: no terminal, an option it
/// rejects — rather than the user choosing nothing (1, 130) or something (0).
/// Only asked when no resume happened: after `become` the status is Claude
/// Code's, and is passed on as it is.
fn fzf_failed(code: Option<i32>) -> bool {
    code == Some(2)
}

/// The first candidate that runs and is new enough for the bindings. A
/// bundled fzf that cannot start — its exec bit lost, the wrong architecture
/// copied in — must not hide a working one on `PATH`; and an fzf older than
/// 0.40 (Ubuntu 22.04 packages 0.29, Debian 12 0.38) rejects
/// `transform-header`, so it is skipped with a note rather than run into an
/// error it would report as "nothing chosen". One whose `--version` itself
/// fails — a bad `FZF_DEFAULT_OPTS` — is skipped the same way, by name.
fn usable_fzf(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find_map(|c| {
        let out = Command::new(c)
            .arg("--version")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() {
            eprintln!(
                "# skipping {}: `fzf --version` failed (check FZF_DEFAULT_OPTS)",
                c.display()
            );
            return None;
        }
        let version = String::from_utf8_lossy(&out.stdout);
        if new_enough(&version) {
            Some(c.clone())
        } else {
            let v = version.split_whitespace().next().unwrap_or("");
            eprintln!(
                "# skipping {}: fzf {v} is older than 0.40, which the picker needs",
                c.display()
            );
            None
        }
    })
}

/// Whether `fzf --version` output names 0.40 or later. Output this cannot read
/// counts as new enough: fzf gets to try, rather than being refused on a guess.
fn new_enough(version: &str) -> bool {
    let first = version.split_whitespace().next().unwrap_or("");
    let mut parts = first.split('.').map(|n| n.parse::<u32>());
    match (parts.next(), parts.next()) {
        (Some(Ok(major)), Some(Ok(minor))) => (major, minor) >= (0, 40),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An install directory holding a `cs` and, if asked, an `fzf` beside it.
    fn install_dir(name: &str, with_fzf: bool) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cs-fzf-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("cs"), "").unwrap();
        if with_fzf {
            std::fs::write(d.join("fzf"), "").unwrap();
        }
        d
    }

    #[test]
    fn a_bundled_fzf_beside_the_binary_is_preferred() {
        let d = install_dir("bundled", true);
        let got = fzf_candidates(Some(&d.join("cs")));
        let bundled = std::fs::canonicalize(&d).unwrap().join("fzf");
        assert_eq!(got, vec![bundled, PathBuf::from("fzf")]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn without_a_bundled_fzf_the_path_is_searched() {
        let d = install_dir("unbundled", false);
        assert_eq!(fzf_candidates(Some(&d.join("cs"))), vec![PathBuf::from("fzf")]);
        assert_eq!(fzf_candidates(None), vec![PathBuf::from("fzf")]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn an_fzf_that_cannot_start_or_is_too_old_is_passed_over() {
        use std::os::unix::fs::PermissionsExt;
        let d = install_dir("versions", false);
        let stub = |name: &str, body: &str, mode: u32| {
            let p = d.join(name);
            std::fs::write(&p, body).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
            p
        };
        // Lost its exec bit, as an archive unpacked by hand can.
        let broken = stub("broken", "#!/bin/sh\necho 0.77.0\n", 0o644);
        let old = stub("old", "#!/bin/sh\necho '0.38.0 (debian)'\n", 0o755);
        let new = stub("new", "#!/bin/sh\necho '0.77.0 (d93e5f50)'\n", 0o755);
        assert_eq!(usable_fzf(&[broken.clone(), old.clone(), new.clone()]), Some(new));
        assert_eq!(usable_fzf(&[broken, old]), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_fzfs_own_error_exit_counts_as_a_failure() {
        assert!(fzf_failed(Some(2)));
        assert!(!fzf_failed(Some(0)));
        assert!(!fzf_failed(Some(1)), "no match is not a failure");
        assert!(!fzf_failed(Some(130)), "Esc is not a failure");
    }

    #[cfg(unix)]
    #[test]
    fn an_fzf_whose_version_check_fails_is_passed_over() {
        use std::os::unix::fs::PermissionsExt;
        let d = install_dir("badopts", false);
        let p = d.join("fzf");
        std::fs::write(&p, "#!/bin/sh\necho 'unknown option: --bogus' >&2\nexit 2\n").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(usable_fzf(&[p]), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn fzf_versions_are_compared_as_numbers() {
        assert!(new_enough("0.40.0"));
        assert!(!new_enough("0.38.0"), "transform-header arrived in 0.40");
        assert!(!new_enough("0.39.0"));
        assert!(new_enough("0.77.0 (d93e5f50)"));
        assert!(new_enough("1.0"));
        assert!(!new_enough("0.29.0 (devel)"));
        assert!(!new_enough("0.9.0"));
        assert!(new_enough("HEAD-abc"), "unreadable output lets fzf try");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_binary_finds_the_fzf_beside_its_target_not_beside_the_link() {
        let d = install_dir("target", true);
        let bin = install_dir("bin", false);
        std::fs::remove_file(bin.join("cs")).unwrap();
        std::os::unix::fs::symlink(d.join("cs"), bin.join("cs")).unwrap();
        let got = fzf_candidates(Some(&bin.join("cs")));
        assert_eq!(got[0], std::fs::canonicalize(&d).unwrap().join("fzf"));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&bin);
    }

    fn args() -> Vec<String> {
        fzf_args(
            "/usr/local/bin/cs",
            Path::new("/tmp/cs-state.json"),
            &Opts { pattern: "needle".into(), ..Default::default() },
        )
    }

    fn arg_starting(prefix: &str) -> String {
        args()
            .into_iter()
            .find(|a| a.starts_with(prefix))
            .unwrap_or_else(|| panic!("no argument starting {prefix}"))
    }

    #[test]
    fn the_query_drives_a_reload_rather_than_fzf_own_filtering() {
        let all = args();
        assert!(all.iter().any(|a| a == "--disabled"), "fzf must not filter: {all:?}");
        let bind = arg_starting("--bind=change:");
        assert!(bind.contains("reload("), "typing has to re-run the search: {bind}");
        assert!(bind.contains("__rows"), "{bind}");
        assert!(bind.contains("{q}"), "the reload has to receive the query: {bind}");
    }

    #[test]
    fn the_starting_query_is_the_pattern_that_was_run() {
        assert_eq!(arg_starting("--query="), "--query=needle");
    }

    #[test]
    fn the_preview_opens_at_the_match_and_is_not_truncated() {
        let p = arg_starting("--preview=");
        assert!(p.contains("--at {q}"), "preview should jump to the match: {p}");
        assert!(p.contains("--highlight {q}"), "{p}");
        assert!(p.contains("--color"), "a piped preview still needs ANSI: {p}");
        assert!(!p.contains("head -"), "the old preview could not show late matches: {p}");
    }

    #[test]
    fn the_preview_can_be_moved_to_the_bottom() {
        let side = arg_starting("--preview-window=");
        assert_eq!(side, "--preview-window=right:55%:wrap");

        let below = fzf_args(
            "/usr/local/bin/cs",
            Path::new("/tmp/cs-state.json"),
            &Opts { preview: "bottom".into(), ..Default::default() },
        );
        assert!(below.iter().any(|a| a == "--preview-window=bottom:50%:wrap"), "{below:?}");
    }

    #[test]
    fn every_filter_key_updates_state_results_and_header_together() {
        for k in ["alt-t", "alt-h", "alt-s", "alt-r", "alt-x", "alt-p", "alt-c"] {
            let b = arg_starting(&format!("--bind={k}:"));
            assert!(b.contains("__toggle"), "{k} should change state: {b}");
            assert!(b.contains("reload("), "{k} should re-run the search: {b}");
            assert!(b.contains("transform-header("), "{k} should redraw the header: {b}");
        }
    }

    #[test]
    fn the_project_key_is_given_the_row_under_the_cursor() {
        assert!(arg_starting("--bind=alt-p:").contains("project {2}"));
    }

    #[test]
    fn alt_enter_hands_the_terminal_to_claude_code() {
        let b = arg_starting("--bind=alt-enter:");
        assert!(b.contains("become("), "resume must replace fzf, not nest under it: {b}");
        assert!(
            b.contains("</dev/tty >/dev/tty)"),
            "become inherits fzf's stdout, cs's capture pipe; the terminal must be handed over: {b}"
        );
        assert!(b.contains("resume {1}"), "{b}");
    }

    #[test]
    fn the_hidden_columns_are_not_displayed() {
        let all = args();
        assert!(all.iter().any(|a| a == "--with-nth=3.."), "{all:?}");
        assert!(all.iter().any(|a| a == "--delimiter=\t"));
    }

    #[test]
    fn interpolated_paths_are_shell_quoted() {
        let odd = fzf_args("/home/some one/bin/cs", Path::new("/tmp/state.json"), &Opts::default());
        let preview = odd.iter().find(|a| a.starts_with("--preview=")).unwrap();
        assert!(preview.contains("'/home/some one/bin/cs'"), "{preview}");
    }

    #[test]
    fn quote_survives_an_embedded_single_quote() {
        assert_eq!(quote("it's"), r"'it'\''s'");
    }
}
