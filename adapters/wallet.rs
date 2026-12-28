//! Development wallet custody and domain-separated review proofs only.
#![forbid(unsafe_code)]
#[path = "balance/base58.rs"]
mod base58;
mod provider;
use std::process::ExitCode;

const SCRIPT: &str = concat!(include_str!("sealed.cjs"), "\n", include_str!("wallet.cjs"));

fn main() -> ExitCode {
    let raw: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = raw.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["create" | "address", _] => {
            let Some(output) = provider::command(SCRIPT, &args, true)
                .and_then(|mut cmd| cmd.output().ok())
                .filter(|out| out.status.success() && out.stdout.len() == 32)
            else {
                return ExitCode::FAILURE;
            };
            let address = base58::encode(&output.stdout);
            println!(r#"{{"address":"{address}","network":"devnet"}}"#);
            ExitCode::SUCCESS
        }
        ["prove", _, "ed25519" | "ml-dsa-65", digest]
            if digest.len() == 64
                && digest.bytes().all(|b| b.is_ascii_hexdigit())
                && *digest == digest.to_ascii_lowercase() =>
        {
            provider::run(SCRIPT, &args, true)
        }
        _ => {
            eprintln!("foxforge-wallet create|address DB | prove DB ed25519|ml-dsa-65 SHA256");
            ExitCode::FAILURE
        }
    }
}
