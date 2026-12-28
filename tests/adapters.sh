#!/bin/sh
# Run in an isolated build directory. Exercise fixtures only.
set -eu
companions="storage runtime platform protocol vault tpm threshold wallet balance lab meraki cloud endpoint ledger witness"
out="${CARGO_TARGET_DIR:-target}/${CARGO_BUILD_TARGET:+$CARGO_BUILD_TARGET/}debug"
cargo build --offline --locked --lib --bin foxforge
for companion in $companions; do
    test ! -e "$out/foxforge-$companion"
done
for companion in $companions; do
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
        storage) python3 -IB tests/storage-adapter.py "$binary" ;;
        runtime) node --disable-warning=ExperimentalWarning tests/runtime.test.cjs "$binary" ;;
        platform) python3 -IB tests/platform-adapter.py "$binary" ;;
        protocol) python3 -IB tests/protocol-adapter.py "$binary" ;;
        vault) node --disable-warning=ExperimentalWarning tests/vault.test.cjs "$binary" ;;
        tpm) python3 -IB tests/tpm-adapter.py "$binary" ;;
        threshold) node --disable-warning=ExperimentalWarning tests/threshold.test.cjs "$binary" ;;
        wallet) node --disable-warning=ExperimentalWarning tests/wallet.test.cjs "$binary" ;;
        balance) python3 -IB tests/balance-adapter.py "$binary" ;;
        lab) python3 -IB tests/lab-adapter.py "$binary" ;;
        *) exit 1 ;;
    esac
done
cargo clippy --offline --locked --all-features --bins -- -D warnings
