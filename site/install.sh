#!/bin/sh
# Install cs-search: a prebuilt `cs` with the fzf its picker was tested with.
#
#   curl -fsSL https://dsasante1.github.io/cs-search/install.sh | sh
#
# Unpacks into ~/.local/share/cs-search and links ~/.local/bin/cs to it. The
# bundled fzf stays in that directory, off PATH, so an fzf you already have
# is neither replaced nor shadowed; `cs` looks beside itself first.
#
# CS_INSTALL_DIR and CS_BIN_DIR move those two places; CS_RELEASE_URL points
# at another release (a tag's download URL, or a local directory for testing).
#
# Everything runs from main(), called on the last line: piped into sh, a
# download cut short would otherwise run whatever half of the script arrived.
set -eu

MARKER=.cs-search-install

say() { printf 'cs-search: %s\n' "$*" >&2; }
die() {
  say "$*"
  exit 1
}

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }

fetch() {
  case "$base" in
    http://* | https://*) curl -fsSL -o "$2" "$base/$1" ;;
    *) cp "$base/$1" "$2" ;;
  esac
}

# An absolute path with symlinks resolved, so the same directory spelled two
# ways (`y/../x`, a relative path, a trailing slash) compares equal, and a link
# written to it is not relative to the bin directory. The deepest existing
# ancestor is resolved; the part that does not exist yet is appended as is,
# and may not contain `.` or `..` — those could only be resolved after the
# directories were created, which is too late to check what they point at.
#
# Fails with status 2 for `.`/`..` in the missing part and 3 for an existing
# directory it cannot enter.
physical() {
  case "$1" in /*) p=$1 ;; *) p=$PWD/$1 ;; esac
  rest=
  while [ ! -d "$p" ]; do
    leaf=${p##*/}
    p=${p%/*}
    [ -n "$p" ] || p=/
    case "$leaf" in . | ..) return 2 ;; esac
    [ -z "$leaf" ] || rest=/$leaf$rest
  done
  resolved=$(cd "$p" 2>/dev/null && pwd -P) || return 3
  [ "$resolved" != / ] || resolved=
  out=$resolved$rest
  printf '%s\n' "${out:-/}"
}

# physical(), or the reason it could not resolve `$2`, named after `$1`.
resolve() {
  if physical "$2"; then return 0; else status=$?; fi
  case $status in
    2) die "cannot resolve $1 ($2): it goes through .. in a directory that does not exist yet" ;;
    *) die "cannot resolve $1 ($2): a directory on the way cannot be entered" ;;
  esac
}

# Refuses every layout in which installing could touch something that is not
# this installer's. Run once up front and again once the parent directories
# exist, since creating them can change what a path resolves to.
check_paths() {
  dir=$(resolve CS_INSTALL_DIR "$dir")
  bin=$(resolve CS_BIN_DIR "$bin")
  link=$bin/cs
  case "$bin/" in
    "$dir/"*) die "CS_BIN_DIR is inside CS_INSTALL_DIR, which is replaced on upgrade" ;;
  esac
  case "$dir/" in
    "$bin/"*) die "CS_INSTALL_DIR is inside CS_BIN_DIR; give it a directory of its own" ;;
  esac
  # The install directory is replaced wholesale on upgrade, so it is only ever
  # one this script made: a marker it writes, not merely a file called `cs`,
  # which a bin directory or a cargo install also has.
  if [ -e "$dir" ] && [ ! -f "$dir/$MARKER" ]; then
    die "$dir exists and was not created by this installer; set CS_INSTALL_DIR to a new directory"
  fi
  # Only a link this installer made is replaced — one into this install, or
  # into an earlier one of its installs that has since been moved. Another
  # program's `cs` is not. A relative link is relative to its own directory.
  if [ -e "$link" ] || [ -L "$link" ]; then
    ours=no
    if [ -L "$link" ]; then
      points_to=$(readlink "$link")
      case "$points_to" in /*) ;; *) points_to=$bin/$points_to ;; esac
      if [ "$points_to" = "$dir/cs" ] || [ -f "$(dirname "$points_to")/$MARKER" ]; then ours=yes; fi
    fi
    [ "$ours" = yes ] || die "$link already exists and is not this installer's link; move it aside or set CS_BIN_DIR"
  fi
}

# On any exit: put a moved-aside install back if the new one never landed,
# then drop the scratch directories. Interrupts exit through here too. Only
# names this run created are touched, and a moved-aside directory is deleted
# only if it carries the marker — anything else is left where it is and named.
cleanup() {
  case "${stage:-}" in
    */.cs-search-stage.*)
      if [ -d "$stage/old" ] && [ ! -e "$dir" ]; then mv "$stage/old" "$dir" || true; fi
      if [ ! -e "$stage/old" ] || { [ -e "$dir" ] && [ -f "$stage/old/$MARKER" ]; }; then
        rm -rf "$stage"
      else
        say "the previous contents of $dir were kept in $stage/old"
      fi
      ;;
  esac
  [ -z "${work:-}" ] || rm -rf "$work"
}

# Staging directories left by an earlier run killed between its two renames,
# which nothing else would ever remove. Each carries its run's pid in its name
# (.cs-search-stage.<pid>.XXXXXX) and the install directory it was swapping in
# `origin`. One whose process still exists is a run in progress and is left
# alone, and so is any stage under an hour old: a pid only says something in
# this pid namespace, and a run in another container sharing the directory,
# or one from an installer that recorded no pid, looks dead while it works.
#
# What a dead run moved aside is treated the way cleanup() would have: put
# back where it came from if that place is now empty, otherwise dropped — and
# only ever if it carries the marker. Anything it cannot place or remove is
# named and left; a sweep never stops the install it runs in.
sweep_stale_stages() {
  for left in "$(dirname "$dir")"/.cs-search-stage.*; do
    # Only real directories this user owns: under a parent others can write
    # to (CS_INSTALL_DIR=/tmp/x), anyone could plant a stage for it to act on.
    # -O is outside POSIX but dash, BusyBox and bash all implement it.
    # shellcheck disable=SC3067
    [ -d "$left" ] && [ ! -L "$left" ] && [ -O "$left" ] || continue
    [ -n "$(find "$left" -maxdepth 0 -mmin +60 2>/dev/null)" ] || continue
    owner=${left##*/.cs-search-stage.}
    owner=${owner%%.*}
    case "$owner" in
      '' | *[!0-9]*) ;;
      # Alive by any test that can tell: kill -0 (ours), /proc (Linux, any
      # owner), ps -p (elsewhere; BusyBox lacks -p, so it is not the only one).
      *) if kill -0 "$owner" 2>/dev/null || [ -d "/proc/$owner" ] ||
        ps -p "$owner" >/dev/null 2>&1; then continue; fi ;;
    esac
    if [ -e "$left/old" ] || [ -L "$left/old" ]; then
      if [ -L "$left/old" ] || [ ! -d "$left/old" ] || [ ! -f "$left/old/$MARKER" ]; then
        say "left $left alone: it holds something that is not an install of this tool; remove it if you do not need it"
        continue
      fi
      origin=$(cat "$left/origin" 2>/dev/null || true)
      # A run only ever swaps an install beside its stage, so an origin
      # anywhere else was not written by one; nothing is moved out of here.
      if [ -z "$origin" ]; then
        say "left $left alone: it holds an earlier install with no record of where it came from; remove it if you do not need it"
        continue
      fi
      if [ "$(dirname "$origin")" != "$(dirname "$left")" ]; then
        say "left $left alone: it says it came from $origin, outside $(dirname "$left"), which no install run writes; remove it if you do not need it"
        continue
      fi
      if [ ! -e "$origin" ]; then
        # say only prints to stderr, so the || branch means "mv failed".
        # shellcheck disable=SC2015
        mv "$left/old" "$origin" 2>/dev/null && say "restored an interrupted install to $origin" ||
          { say "left $left alone: could not restore it to $origin"; continue; }
      fi
    fi
    rm -rf "$left" 2>/dev/null || say "could not remove $left; remove it by hand"
  done
}

main() {
  repo=https://github.com/dsasante1/cs-search
  base=${CS_RELEASE_URL:-$repo/releases/latest/download}
  if [ -z "${HOME:-}" ] && { [ -z "${CS_INSTALL_DIR:-}" ] || [ -z "${CS_BIN_DIR:-}" ]; }; then
    die "HOME is not set; set it, or set both CS_INSTALL_DIR and CS_BIN_DIR"
  fi
  # cleanup() reads these; values inherited from the environment are not ours.
  stage=
  work=
  dir=${CS_INSTALL_DIR:-$HOME/.local/share/cs-search}
  bin=${CS_BIN_DIR:-$HOME/.local/bin}
  # Checked before resolving, which would follow the link it is asking about.
  [ ! -L "${dir%/}" ] || die "$dir is a symlink; point CS_INSTALL_DIR at a real directory"
  check_paths

  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64 | Linux-amd64) target=x86_64-unknown-linux-musl ;;
    Linux-aarch64 | Linux-arm64) target=aarch64-unknown-linux-musl ;;
    # No macOS archive is published yet; say so rather than fail a download.
    Darwin-*) die "no prebuilt binary for macOS yet; build from source: $repo#install" ;;
    *) die "no prebuilt binary for $(uname -s) $(uname -m); build from source: $repo#install" ;;
  esac

  trap cleanup EXIT
  trap 'exit 130' INT TERM HUP
  work=$(mktemp -d)
  name=cs-$target
  say "downloading $name"
  fetch "$name.tar.gz" "$work/$name.tar.gz" || die "download failed from $base/$name.tar.gz"
  fetch "$name.tar.gz.sha256" "$work/$name.tar.gz.sha256" || die "checksum download failed"
  (cd "$work" && sha256 -c "$name.tar.gz.sha256" >/dev/null) || die "checksum mismatch; nothing was installed"
  tar xzf "$work/$name.tar.gz" -C "$work"
  : >"$work/$name/$MARKER"

  # Stage beside the target so the final moves are renames on one filesystem,
  # under names nobody else can be using.
  mkdir -p "$(dirname "$dir")" "$bin" || die "cannot create $(dirname "$dir") or $bin"
  check_paths
  sweep_stale_stages
  stage=$(mktemp -d "$(dirname "$dir")/.cs-search-stage.$$.XXXXXX")
  printf '%s\n' "$dir" >"$stage/origin"
  cp -R "$work/$name" "$stage/new"
  if [ -e "$dir" ]; then mv "$dir" "$stage/old"; fi
  mv "$stage/new" "$dir"
  ln -sf "$dir/cs" "$link"

  say "installed to $dir, linked from $link"
  on_path=no
  old_ifs=$IFS
  IFS=:
  for entry in $PATH; do
    if [ -n "$entry" ] && [ "$entry" -ef "$bin" ]; then on_path=yes; fi
  done
  IFS=$old_ifs
  if [ "$on_path" = yes ]; then
    found=$(command -v cs || true)
    [ "$found" -ef "$link" ] || say "warning: $found comes before $link on your PATH, so \`cs\` still runs that one"
  else
    say "$bin is not on your PATH; add it, e.g.: export PATH=\"$bin:\$PATH\""
  fi
}

main "$@"
