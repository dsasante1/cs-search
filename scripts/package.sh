#!/bin/sh
# Package a built `cs` with a pinned fzf into a release archive.
#
#   scripts/package.sh <rust-target> <fzf-platform> <fzf-version> <out-dir>
#   scripts/package.sh x86_64-unknown-linux-musl linux_amd64 0.77.0 dist
#
# The fzf archive is checked against the checksums fzf publishes alongside it;
# a mismatch stops the release rather than shipping somebody else's binary.
# Asset names carry no version, so releases/latest/download/<name> is a stable
# URL for install.sh.
set -eu

target=$1 fzf_platform=$2 fzf_version=$3 out=$4
bin=target/$target/release/cs
[ -x "$bin" ] || { echo "no binary at $bin; build it first" >&2; exit 1; }

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fzf_tar=fzf-$fzf_version-$fzf_platform.tar.gz
fzf_url=https://github.com/junegunn/fzf/releases/download/v$fzf_version
curl -fsSL -o "$work/$fzf_tar" "$fzf_url/$fzf_tar"
curl -fsSL -o "$work/sums" "$fzf_url/fzf_${fzf_version}_checksums.txt"
(cd "$work" && grep " $fzf_tar\$" sums | sha256 -c -)

name=cs-$target
stage=$work/$name
mkdir -p "$stage"
tar xzf "$work/$fzf_tar" -C "$stage" fzf
curl -fsSL -o "$stage/LICENSE-fzf" "https://raw.githubusercontent.com/junegunn/fzf/v$fzf_version/LICENSE"
cp "$bin" LICENSE-MIT LICENSE-APACHE README.md "$stage/"
chmod 755 "$stage/cs" "$stage/fzf"

mkdir -p "$out"
tar czf "$out/$name.tar.gz" -C "$work" "$name"
(cd "$out" && sha256 "$name.tar.gz" > "$name.tar.gz.sha256")
echo "$out/$name.tar.gz"
