//! Coordinate a pinned two-of-three FROST group using separately held shares.
#![forbid(unsafe_code)]
mod provider;
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(dir) = std::env::var_os("FOXFORGE_NOBLE_DIR") else {
        eprintln!("set FOXFORGE_NOBLE_DIR to a trusted, pinned node_modules directory");
        return ExitCode::FAILURE;
    };
    let module = std::path::PathBuf::from(dir).join("@noble/curves/ed25519.js");
    if !module.is_absolute() || !module.is_file() {
        return ExitCode::FAILURE;
    }
    let raw: Vec<_> = std::env::args().skip(1).collect();
    let mut args: Vec<_> = raw.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["deal", _] => {}
        ["sign" | "aggregate", _, "12" | "13" | "23", hash]
            if hash.len() == 64
                && hash.bytes().all(|b| b.is_ascii_hexdigit())
                && *hash == hash.to_ascii_lowercase() => {}
        _ => {
            eprintln!("foxforge-threshold deal DIR | sign SHARE PAIR SHA256 | aggregate GROUP PAIR SHA256");
            return ExitCode::FAILURE;
        }
    }
    args.push(module.to_str().unwrap_or_default());
    provider::run(
        concat!(
            include_str!("sealed.cjs"),
            "\n",
            include_str!("threshold.cjs")
        ),
        &args,
        true,
    )
}
