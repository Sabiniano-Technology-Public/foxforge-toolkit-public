#!/bin/sh
# Run in an isolated build directory. Exercise fixtures only.
set -eu
out="${CARGO_TARGET_DIR:-target}/${CARGO_BUILD_TARGET:+$CARGO_BUILD_TARGET/}debug"
cargo build --offline --locked --lib --bin foxforge
for companion in meraki cloud endpoint ledger witness; do
    test ! -e "$out/foxforge-$companion"
done
for companion in meraki cloud endpoint ledger witness; do
    echo "Verifying optional $companion adapter"
    cargo build --offline --locked --features "adapter-$companion" --bin "foxforge-$companion"
    binary="$out/foxforge-$companion"
    case $companion in
        meraki)
            set -- --edition=2021 -D warnings --cfg fake_curl
            if [ -n "${CARGO_BUILD_TARGET:-}" ]; then
                set -- "$@" --target "$CARGO_BUILD_TARGET"
            fi
            if [ "${CARGO_BUILD_TARGET:-}" = x86_64-unknown-linux-musl ]; then
                set -- "$@" -C linker=rust-lld
            fi
            rustc "$@" --extern "foxforge=$out/libfoxforge.rlib" adapters/meraki.rs -o "$binary-test"
            python3 -IB tests/meraki-adapter.py "$binary" "$binary-test"
            ;;
        cloud) python3 -IB tests/cloud-adapter.py "$binary" ;;
        ledger) python3 -IB tests/ledger-adapter.py "$binary" ;;
        witness) node tests/witness.test.cjs "$binary" ;;
        endpoint) python3 -IB tests/endpoint-adapter.py "$binary" "$out/foxforge" ;;
    esac
done
cargo clippy --offline --locked --all-features --bins -- -D warnings
