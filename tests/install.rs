//! `site/install.sh` run for real against a fake release in a temp directory.
//!
//! The installer replaces a directory wholesale on upgrade and writes a link
//! into a bin directory the user already owns, so the cases worth pinning are
//! the ones where it must refuse: a directory it did not make, a `cs` that
//! belongs to another program, and a script cut short by a dropped download.
//! The archive holds stub scripts rather than real binaries; nothing here
//! touches the network or the caller's home.

// Linux only: the installer has no macOS archive to fetch yet and refuses
// there, by design.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const TARGETS: &[&str] = &["x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl"];

const SCRIPT: &str = include_str!("../site/install.sh");

struct World {
    root: PathBuf,
}

impl World {
    /// A temp root holding `release/` with one stub archive per target.
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "cs-install-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        let release = root.join("release");
        std::fs::create_dir_all(&release).unwrap();
        for t in TARGETS {
            let name = format!("cs-{t}");
            let stage = root.join("stage").join(&name);
            std::fs::create_dir_all(&stage).unwrap();
            std::fs::write(stage.join("cs"), "#!/bin/sh\necho stub-cs\n").unwrap();
            std::fs::write(stage.join("fzf"), "#!/bin/sh\n").unwrap();
            sh(&format!(
                "chmod 755 '{s}/cs' '{s}/fzf' && tar czf '{r}/{name}.tar.gz' -C '{p}' '{name}' && \
                 cd '{r}' && {{ sha256sum '{name}.tar.gz' 2>/dev/null || shasum -a 256 '{name}.tar.gz'; }} \
                 > '{name}.tar.gz.sha256'",
                s = stage.display(),
                r = release.display(),
                p = stage.parent().unwrap().display(),
            ));
        }
        World { root }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    /// Runs `script` on stdin, the way `curl … | sh` does.
    fn install_with(&self, script: &str, dir: &Path, bin: &Path) -> Output {
        self.install_in(script, dir, bin, &self.root, None)
    }

    /// As `install_with`, from working directory `cwd` and, if given, with
    /// `PATH` replaced.
    fn install_in(
        &self,
        script: &str,
        dir: &Path,
        bin: &Path,
        cwd: &Path,
        path: Option<&str>,
    ) -> Output {
        let mut cmd = Command::new("sh");
        if let Some(p) = path {
            cmd.env("PATH", p);
        }
        let mut child = cmd
            .current_dir(cwd)
            .env("HOME", self.path("home"))
            .env("CS_RELEASE_URL", self.path("release"))
            .env("CS_INSTALL_DIR", dir)
            .env("CS_BIN_DIR", bin)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        child.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    }

    fn install(&self, dir: &Path, bin: &Path) -> Output {
        self.install_with(SCRIPT, dir, bin)
    }

    fn default_dirs(&self) -> (PathBuf, PathBuf) {
        (self.path("home/.local/share/cs-search"), self.path("home/.local/bin"))
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn sh(cmd: &str) {
    let ok = Command::new("sh").arg("-c").arg(cmd).status().unwrap().success();
    assert!(ok, "setup command failed: {cmd}");
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// What `cs` on the link runs, or None if the link leads nowhere.
fn runs(link: &Path) -> Option<String> {
    let out = Command::new(link).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

#[test]
fn a_fresh_install_and_a_reinstall_both_leave_a_working_link() {
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    for round in 0..2 {
        let o = w.install(&dir, &bin);
        assert!(o.status.success(), "round {round}: {}", stderr(&o));
        assert_eq!(runs(&bin.join("cs")).as_deref(), Some("stub-cs"), "round {round}");
        assert!(dir.join("fzf").is_file(), "the bundled fzf sits beside cs");
        assert!(!bin.join("fzf").exists(), "and never on the bin directory");
    }
    let leftovers: Vec<_> = std::fs::read_dir(dir.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n != "cs-search")
        .collect();
    assert!(leftovers.is_empty(), "staging directories were left behind: {leftovers:?}");
}

#[test]
fn a_directory_with_someone_elses_cs_in_it_is_refused_and_left_untouched() {
    let w = World::new();
    // A cargo-install bin directory: a real `cs` and the tools beside it.
    let cargo_bin = w.path("home/.cargo/bin");
    std::fs::create_dir_all(&cargo_bin).unwrap();
    std::fs::write(cargo_bin.join("cs"), "#!/bin/sh\n").unwrap();
    std::fs::write(cargo_bin.join("rustc"), "keep me").unwrap();

    let o = w.install(&cargo_bin, &w.path("home/.local/bin"));
    assert!(!o.status.success(), "a directory the installer did not make must be refused");
    assert!(stderr(&o).contains("not created by this installer"), "{}", stderr(&o));
    assert_eq!(std::fs::read_to_string(cargo_bin.join("rustc")).unwrap(), "keep me");
}

#[test]
fn the_bin_directory_is_never_taken_for_the_install_directory() {
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    assert!(w.install(&dir, &bin).status.success());
    std::fs::write(bin.join("othertool"), "keep me").unwrap();

    // The link the first run made satisfied the old "has a cs" check.
    let o = w.install(&bin, &bin);
    assert!(!o.status.success());
    assert_eq!(std::fs::read_to_string(bin.join("othertool")).unwrap(), "keep me");
    assert_eq!(runs(&bin.join("cs")).as_deref(), Some("stub-cs"), "the first install still works");
}

#[test]
fn another_programs_cs_in_the_bin_directory_is_not_replaced() {
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("cs"), "#!/bin/sh\necho coursier\n").unwrap();
    sh(&format!("chmod 755 '{}'", bin.join("cs").display()));

    let o = w.install(&dir, &bin);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("not this installer's link"), "{}", stderr(&o));
    assert_eq!(runs(&bin.join("cs")).as_deref(), Some("coursier"));
    assert!(!dir.exists(), "refused before anything was written");
}

#[test]
fn a_trailing_slash_names_the_same_install_directory() {
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    assert!(w.install(&dir, &bin).status.success());
    let slashed = PathBuf::from(format!("{}/", dir.display()));
    let o = w.install(&slashed, &bin);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(runs(&bin.join("cs")).as_deref(), Some("stub-cs"));
    assert!(!dir.join(".new").exists() && !dir.join("new").exists());
}

#[test]
fn a_script_cut_short_at_any_line_never_breaks_an_existing_install() {
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    assert!(w.install(&dir, &bin).status.success());
    // Every prefix a dropped download could deliver, ending at a line break.
    let ends: Vec<usize> = SCRIPT.match_indices('\n').map(|(i, _)| i + 1).collect();
    for &end in &ends[..ends.len() - 1] {
        let _ = w.install_with(&SCRIPT[..end], &dir, &bin);
        assert_eq!(
            runs(&bin.join("cs")).as_deref(),
            Some("stub-cs"),
            "after a script cut at byte {end}, `cs` no longer runs"
        );
    }
}

#[test]
fn a_relative_install_dir_still_gives_a_link_that_works() {
    let w = World::new();
    let bin = w.path("home/.local/bin");
    std::fs::create_dir_all(w.path("home")).unwrap();
    let o = w.install_in(SCRIPT, Path::new("rel/cs-search"), &bin, &w.path("home"), None);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(runs(&bin.join("cs")).as_deref(), Some("stub-cs"), "the link must be absolute");
}

#[test]
fn an_install_dir_inside_the_bin_dir_or_the_link_itself_is_refused_before_writing() {
    let w = World::new();
    let bin = w.path("home/.local/bin");
    for dir in [bin.join("cs"), bin.join("sub")] {
        let o = w.install(&dir, &bin);
        assert!(!o.status.success(), "{} should be refused", dir.display());
        assert!(!dir.exists(), "{} was written before the refusal", dir.display());
    }
}

#[test]
fn the_same_directory_spelled_two_ways_is_refused_before_writing() {
    let w = World::new();
    let bin = w.path("home/x");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(w.path("home/y")).unwrap();
    let o = w.install(&w.path("home/y/../x"), &bin);
    assert!(!o.status.success());
    assert!(!bin.join("cs").exists() && !bin.join(".cs-search-install").exists());
}

#[test]
fn moving_the_install_dir_replaces_the_link_to_the_old_one() {
    let w = World::new();
    let bin = w.path("home/.local/bin");
    assert!(w.install(&w.path("home/old-place"), &bin).status.success());
    let o = w.install(&w.path("home/new-place"), &bin);
    assert!(o.status.success(), "the old link is this installer's own: {}", stderr(&o));
    assert_eq!(
        std::fs::read_link(bin.join("cs")).unwrap(),
        w.path("home/new-place/cs"),
        "the link follows the move"
    );
}

#[test]
fn the_path_check_compares_directories_not_spellings() {
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    let sys = std::env::var("PATH").unwrap_or_default();
    // A trailing slash on the PATH entry is the same directory.
    let path = format!("{}/:{sys}", bin.display());
    let o = w.install_in(SCRIPT, &dir, &bin, &w.root, Some(&path));
    assert!(o.status.success());
    let err = stderr(&o);
    assert!(!err.contains("not on your PATH") && !err.contains("warning"), "{err}");

    // A different `cs` earlier on PATH is reported.
    let earlier = w.path("earlier");
    std::fs::create_dir_all(&earlier).unwrap();
    std::fs::write(earlier.join("cs"), "#!/bin/sh\n").unwrap();
    sh(&format!("chmod 755 '{}'", earlier.join("cs").display()));
    let path = format!("{}:{}:{sys}", earlier.display(), bin.display());
    let o = w.install_in(SCRIPT, &dir, &bin, &w.root, Some(&path));
    assert!(stderr(&o).contains("comes before"), "{}", stderr(&o));
}

#[test]
fn an_unset_home_is_named_rather_than_a_shell_error() {
    let w = World::new();
    let mut child = Command::new("sh")
        .env_remove("HOME")
        .env("CS_RELEASE_URL", w.path("release"))
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    child.stdin.take().unwrap().write_all(SCRIPT.as_bytes()).unwrap();
    let o = child.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("HOME is not set"), "{}", stderr(&o));
}

#[test]
fn dotdot_through_a_missing_directory_is_refused_and_the_bin_dir_survives() {
    let w = World::new();
    let bin = w.path("home/x");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("mytool"), "keep me").unwrap();
    // `y` does not exist, so `y/..` cannot be resolved until it is created —
    // by which time `y/../x` is the bin directory.
    let o = w.install(&w.path("home/y/../x"), &bin);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("cannot resolve"), "{}", stderr(&o));
    assert_eq!(std::fs::read_to_string(bin.join("mytool")).unwrap(), "keep me");
    assert!(!w.path("home/y").exists(), "refused before creating anything");
}

#[test]
fn a_stage_variable_inherited_from_the_environment_is_never_cleaned_up() {
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    let precious = w.path("home/prod");
    std::fs::create_dir_all(&precious).unwrap();
    std::fs::write(precious.join("data"), "keep me").unwrap();
    // The download fails, so the script exits through its cleanup.
    let mut child = Command::new("sh")
        .env("HOME", w.path("home"))
        .env("CS_RELEASE_URL", w.path("no-such-release"))
        .env("CS_INSTALL_DIR", &dir)
        .env("CS_BIN_DIR", &bin)
        .env("stage", &precious)
        .env("work", &precious)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    child.stdin.take().unwrap().write_all(SCRIPT.as_bytes()).unwrap();
    assert!(!child.wait_with_output().unwrap().status.success());
    assert_eq!(std::fs::read_to_string(precious.join("data")).unwrap(), "keep me");
}

#[test]
fn a_relative_link_is_judged_from_its_own_directory_not_the_callers() {
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    // Another program's `cs`, linked relatively: bin/cs -> other/cs.
    std::fs::create_dir_all(bin.join("other")).unwrap();
    std::fs::write(bin.join("other/cs"), "#!/bin/sh\necho other\n").unwrap();
    std::os::unix::fs::symlink("other/cs", bin.join("cs")).unwrap();
    // The caller's directory happens to hold an `other/` carrying the marker.
    std::fs::create_dir_all(w.path("cwd/other")).unwrap();
    std::fs::write(w.path("cwd/other/.cs-search-install"), "").unwrap();

    let o = w.install_in(SCRIPT, &dir, &bin, &w.path("cwd"), None);
    assert!(!o.status.success(), "another program's relative link must be refused");
    assert_eq!(std::fs::read_link(bin.join("cs")).unwrap(), PathBuf::from("other/cs"));
}

/// A pid that names no live process: a child that has already exited.
fn dead_pid() -> u32 {
    let gone = Command::new("true").spawn().unwrap();
    let pid = gone.id();
    let _ = { gone }.wait();
    pid
}

/// A staging directory as a run killed mid-swap leaves it: what it moved
/// aside in `old`, carrying the marker, and where that came from in `origin`.
fn stage(parent: &Path, name: &str, origin: Option<&Path>, marked: bool) -> PathBuf {
    let s = parent.join(name);
    std::fs::create_dir_all(s.join("old")).unwrap();
    std::fs::write(s.join("old/cs"), "#!/bin/sh\necho restored\n").unwrap();
    if marked {
        std::fs::write(s.join("old/.cs-search-install"), "").unwrap();
    }
    if let Some(o) = origin {
        std::fs::write(s.join("origin"), format!("{}\n", o.display())).unwrap();
    }
    age(&s);
    s
}

/// Two hours ago, past the hour under which every stage is left alone. Set
/// through the file API rather than `touch -d`, which BusyBox rejects.
fn age(p: &Path) {
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 60 * 60);
    std::fs::File::open(p).unwrap().set_modified(then).unwrap();
}

#[test]
fn staging_left_by_a_killed_run_is_swept_but_a_live_runs_is_not() {
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    let parent = dir.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&parent).unwrap();
    let gone = dead_pid();
    // Dead, and its install is back in place (here: this run's own target).
    let stale = stage(&parent, &format!(".cs-search-stage.{gone}.abc123"), Some(&dir), true);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(".cs-search-install"), "").unwrap();
    // A run still going: this test process stands in for it.
    let live =
        stage(&parent, &format!(".cs-search-stage.{}.def456", std::process::id()), None, true);
    // Dead, but what it moved aside is not an install of ours: kept.
    let foreign = stage(&parent, &format!(".cs-search-stage.{gone}.ghi789"), None, false);
    // Made by the released installer (no pid in the name) a moment ago: its
    // run may still be going, so it is kept.
    let young = parent.join(".cs-search-stage.XyZ123");
    std::fs::create_dir_all(young.join("new")).unwrap();

    let o = w.install(&dir, &bin);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(!stale.exists(), "a dead run's staging is swept");
    assert!(live.exists(), "a live run's staging is left alone");
    assert!(foreign.join("old/cs").exists(), "unmarked content is never removed");
    assert!(young.exists(), "an unpidded stage under an hour old may be live");
}

#[test]
fn an_install_a_killed_run_moved_aside_is_put_back_not_deleted() {
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    let parent = dir.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&parent).unwrap();
    // A run killed between its two renames: its install exists only here.
    let other = parent.join("other-install");
    let left =
        stage(&parent, &format!(".cs-search-stage.{}.abc123", dead_pid()), Some(&other), true);

    let o = w.install(&dir, &bin);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(!left.exists());
    assert!(other.join("cs").exists(), "the interrupted install is restored where it was");
    assert!(stderr(&o).contains("restored"), "{}", stderr(&o));
}

#[test]
fn a_stale_stage_that_cannot_be_removed_does_not_stop_the_install() {
    use std::os::unix::fs::PermissionsExt;
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    let parent = dir.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&parent).unwrap();
    let left = parent.join(format!(".cs-search-stage.{}.abc123", dead_pid()));
    std::fs::create_dir_all(left.join("locked/inner")).unwrap();
    std::fs::set_permissions(left.join("locked"), std::fs::Permissions::from_mode(0o555)).unwrap();
    age(&left);

    let o = w.install(&dir, &bin);
    std::fs::set_permissions(left.join("locked"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(runs(&bin.join("cs")).as_deref(), Some("stub-cs"));
    assert!(stderr(&o).contains("could not remove"), "{}", stderr(&o));
}

#[test]
fn a_stage_never_restores_outside_its_own_parent() {
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    let parent = dir.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&parent).unwrap();
    // An origin a run could not have written: somewhere outside the parent.
    let elsewhere = w.path("home/.config/autostart");
    // Its parent exists, so a move there would succeed if it were allowed.
    std::fs::create_dir_all(elsewhere.parent().unwrap()).unwrap();
    let left =
        stage(&parent, &format!(".cs-search-stage.{}.abc123", dead_pid()), Some(&elsewhere), true);

    let o = w.install(&dir, &bin);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(!elsewhere.exists(), "nothing is moved outside the stage's parent");
    assert!(left.join("old/cs").exists(), "the stage is left as it was, and named");
    assert!(stderr(&o).contains("left"), "{}", stderr(&o));
}

#[test]
fn a_symlinked_old_is_never_restored() {
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    let parent = dir.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&parent).unwrap();
    let real = w.path("home/real-install");
    std::fs::create_dir_all(&real).unwrap();
    std::fs::write(real.join(".cs-search-install"), "").unwrap();
    let target = parent.join("would-be-restored");
    let left = parent.join(format!(".cs-search-stage.{}.abc123", dead_pid()));
    std::fs::create_dir_all(&left).unwrap();
    std::os::unix::fs::symlink(&real, left.join("old")).unwrap();
    std::fs::write(left.join("origin"), format!("{}\n", target.display())).unwrap();
    age(&left);

    let o = w.install(&dir, &bin);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(std::fs::symlink_metadata(&target).is_err(), "a link is not restored as an install");
}

#[test]
fn an_unpidded_stage_over_an_hour_old_is_swept() {
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    let parent = dir.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(parent.join(".cs-search-stage.XyZ123/new")).unwrap();
    age(&parent.join(".cs-search-stage.XyZ123"));

    let o = w.install(&dir, &bin);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(!parent.join(".cs-search-stage.XyZ123").exists());
}

#[test]
fn a_recent_stage_whose_pid_looks_dead_is_left_alone() {
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    let parent = dir.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&parent).unwrap();
    // A run in another pid namespace looks dead from here; it is minutes old.
    let busy = parent.join(format!(".cs-search-stage.{}.abc123", dead_pid()));
    std::fs::create_dir_all(busy.join("new")).unwrap();

    let o = w.install(&dir, &bin);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(busy.join("new").exists(), "a stage under an hour old may belong to a live run");
}

#[test]
fn an_earlier_install_with_no_recorded_origin_is_kept_and_named() {
    let w = World::new();
    let (dir, bin) = w.default_dirs();
    let parent = dir.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&parent).unwrap();
    let left = stage(&parent, ".cs-search-stage.XyZ789", None, true);

    let o = w.install(&dir, &bin);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(left.join("old/cs").exists(), "where it belongs is unknown, so it is not dropped");
    assert!(stderr(&o).contains("no record of where it came from"), "{}", stderr(&o));
}
