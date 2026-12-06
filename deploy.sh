#!/usr/bin/env bash
# Run ./deploy.sh ftp.cluster027.hosting.ovh.net kostyrkalu/tools/reflower
# Requires lftp and the Rust tools in README.md. Store FTP credentials in ~/.netrc (chmod 600).
set -euo pipefail

host=${1:?FTP hostname required}
remote_dir=${2:?Remote directory required}
# Only pass hostname and path characters to lftp's command parser.
[[ $host =~ ^[[:alnum:]][[:alnum:].-]*$ && $remote_dir =~ ^[[:alnum:]_./][[:alnum:]_./-]*$ ]] ||
  { echo 'Use a bare FTP hostname and a simple remote directory path.' >&2; exit 2; }

# Build the browser module beside the static page.
cd -- "$(dirname -- "$0")"
cargo build --locked --release --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir web/pkg target/wasm32-unknown-unknown/release/reflower.wasm

# Upload the application and its test passages over FTPS, replacing each file once sent.
cd web
lftp --norc -c "
  set cmd:fail-exit yes; set xfer:use-temp-file yes
  set ftp:ssl-force yes; set ftp:ssl-protect-data yes; set ssl:verify-certificate yes
  open $host
  mput -d -O $remote_dir pkg/reflower_bg.wasm pkg/reflower.js static/test.txt static/test-paragon.txt \
    app.js editor.js styles.css index.html
"

