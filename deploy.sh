#!/usr/bin/env bash
# Run ./deploy.sh with lftp and wasm-bindgen-cli 0.2.130 installed.
# Enable SFTP for the OVH user and store its credentials in ~/.netrc (chmod 600).
set -euo pipefail

# Build the browser module beside the static page.
cd -- "$(dirname -- "$0")"
cargo build --locked --release --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir web/pkg target/wasm32-unknown-unknown/release/reflower.wasm

# A bare hostname lets lftp read the existing login from ~/.netrc.
cd web
lftp --norc -c '
  set cmd:fail-exit yes; set xfer:use-temp-file yes
  set cmd:default-protocol sftp
  open -p 22 ftp.cluster027.hosting.ovh.net
  mput -d -O kostyrkalu/tools/reflower pkg/reflower_bg.wasm pkg/reflower.js static/test.txt static/test-paragon.txt app.js editor.js styles.css index.html
'

