//! `scripts/release-flags.sh`: which tags become the release that
//! `install.sh` hands to everyone. Its input is the published stable
//! releases, one per line, as `gh release list` prints them.

#![cfg(unix)]

use std::io::Write;
use std::process::{Command, Stdio};

fn flags(tag: &str, existing: &[&str]) -> String {
    let mut child = Command::new("sh")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/release-flags.sh"))
        .arg(tag)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let listed: String = existing.iter().map(|t| format!("{t}\n")).collect();
    // The script never reads its input for a prerelease tag and may have
    // exited already, so a broken pipe here is expected; its output and exit
    // status are what the tests judge.
    let _ = child.stdin.take().unwrap().write_all(listed.as_bytes());
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

#[test]
fn a_release_candidate_is_a_prerelease_and_never_latest() {
    assert_eq!(flags("v0.3.0-rc.1", &["v0.2.0", "v0.3.0-rc.1"]), "--prerelease --latest=false");
}

#[test]
fn a_fix_on_an_older_line_does_not_become_latest() {
    assert_eq!(flags("v0.2.5", &["v0.2.0", "v0.3.0", "v0.2.5"]), "--latest=false");
}

#[test]
fn the_highest_stable_tag_is_latest_comparing_numbers_not_text() {
    assert_eq!(flags("v0.10.0", &["v0.9.9", "v0.10.0", "v0.11.0-rc.1"]), "--latest");
}

#[test]
fn the_first_release_is_latest_even_if_the_tag_list_is_empty() {
    assert_eq!(flags("v0.2.0", &[]), "--latest");
}

#[test]
fn a_tag_that_is_not_plain_major_minor_patch_is_a_prerelease() {
    for tag in ["v0.10.0rc1", "v1", "v0.3.0.1", "v1.2.3+build"] {
        assert_eq!(flags(tag, &["v0.2.0"]), "--prerelease --latest=false", "{tag}");
    }
}

#[test]
fn junk_in_the_release_list_cannot_hold_a_real_release_back() {
    assert_eq!(flags("v0.3.0", &["v0.2.0", "v1", "v0.3.0.1", "v0.10.0rc1", ""]), "--latest");
}

#[test]
fn input_without_a_final_newline_is_not_glued_to_the_tag() {
    let mut child = Command::new("sh")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/release-flags.sh"))
        .arg("v0.3.0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"v0.2.0\nv0.3.0").unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap().trim(), "--latest");
}

#[test]
fn highest_names_the_highest_stable_release_or_nothing() {
    assert_eq!(flags("--highest", &["v0.9.9", "v0.10.0", "v0.11.0-rc.1", "v1"]), "v0.10.0");
    assert_eq!(flags("--highest", &["v0.3.0-rc.1"]), "");
    assert_eq!(flags("--highest", &[]), "");
}
