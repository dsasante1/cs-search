#!/bin/sh
# Rebuild site/demo.gif from site/demo.tape against a made-up corpus.
#
# Needs vhs (https://github.com/charmbracelet/vhs) with ttyd and ffmpeg on PATH,
# and fzf. The corpus is generated fresh each time so its dates stay recent.
set -eu
cd "$(dirname "$0")/.."
cargo build --release --quiet
rm -rf /tmp/cs-demo
cargo run --quiet --example demo_corpus -- /tmp/cs-demo
vhs site/demo.tape
