#!/bin/sh
# Usage from the source root: sh tools/build-browser.sh PATH_TO_NATIVE_CLI > review.local.html
set -eu
test "$#" = 1
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
target=wasm32-unknown-unknown
rustc --edition=2021 --target "$target" --crate-name foxforge --crate-type=rlib \
    -C opt-level=s src/lib.rs -o "$tmp/libfoxforge.rlib"
rustc --edition=2021 --target "$target" --crate-type=cdylib --extern "foxforge=$tmp/libfoxforge.rlib" \
    -C opt-level=s -C strip=symbols -C panic=abort tools/qos_wasm.rs -o "$tmp/qos.wasm"
"$1" workspace > "$tmp/workspace.html"
python3 -IB - "$tmp" <<'PY'
import base64
from pathlib import Path
import sys
root = Path(sys.argv[1])
page = (root / "workspace.html").read_text(encoding="utf-8")
module = base64.b64encode((root / "qos.wasm").read_bytes()).decode("ascii")
slot = '<template id="engine"></template>'
assert page.count(slot) == page.count("script-src 'sha256-") == 1
page = page.replace(slot, '<template id="engine">' + module + '</template>')
page = page.replace("script-src 'sha256-", "script-src 'wasm-unsafe-eval' 'sha256-")
sys.stdout.buffer.write(page.encode("utf-8"))
PY
