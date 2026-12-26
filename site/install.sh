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
set -eu

repo=https://github.com/dsasante1/cs-search
base=${CS_RELEASE_URL:-$repo/releases/latest/download}
dir=${CS_INSTALL_DIR:-$HOME/.local/share/cs-search}
bin=${CS_BIN_DIR:-$HOME/.local/bin}

say() { printf 'cs-search: %s\n' "$*" >&2; }
die() { say "$*"; exit 1; }

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64 | Linux-amd64) target=x86_64-unknown-linux-musl ;;
  Linux-aarch64 | Linux-arm64) target=aarch64-unknown-linux-musl ;;
  Darwin-x86_64) target=x86_64-apple-darwin ;;
  Darwin-arm64) target=aarch64-apple-darwin ;;
  *) die "no prebuilt binary for $(uname -s) $(uname -m); build from source: $repo#install" ;;
esac

fetch() {
  case "$base" in
    http://* | https://*) curl -fsSL -o "$2" "$base/$1" ;;
    *) cp "$base/$1" "$2" ;;
  esac
}
sha256() { if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
name=cs-$target
say "downloading $name"
fetch "$name.tar.gz" "$work/$name.tar.gz" || die "download failed from $base/$name.tar.gz"
fetch "$name.tar.gz.sha256" "$work/$name.tar.gz.sha256" || die "checksum download failed"
(cd "$work" && sha256 -c "$name.tar.gz.sha256" >/dev/null) || die "checksum mismatch; nothing was installed"
tar xzf "$work/$name.tar.gz" -C "$work"

# Swap the whole directory so a failed copy never leaves half an install, and
# only ever remove a directory that holds a previous install of this tool.
if [ -e "$dir" ] && [ ! -f "$dir/cs" ]; then
  die "$dir exists and is not a cs-search install; set CS_INSTALL_DIR"
fi
mkdir -p "$(dirname "$dir")" "$bin"
rm -rf "$dir.new"
cp -R "$work/$name" "$dir.new"
if [ -e "$dir" ]; then
  rm -rf "$dir.old"
  mv "$dir" "$dir.old"
fi
mv "$dir.new" "$dir"
rm -rf "$dir.old"
ln -sf "$dir/cs" "$bin/cs"

say "installed to $dir, linked from $bin/cs"
case ":$PATH:" in
  *":$bin:"*) ;;
  *) say "$bin is not on your PATH; add it, e.g.: export PATH=\"$bin:\$PATH\"" ;;
esac
