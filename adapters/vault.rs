//! Restricted loopback TLS gateway and encrypted credential service.
#![forbid(unsafe_code)]
mod provider;
use std::path::Path;
use std::process::{Command, ExitCode};

#[cfg(unix)]
fn certificate(dir: &Path) -> bool {
    use std::os::unix::fs::DirBuilderExt;
    if std::fs::DirBuilder::new().mode(0o700).create(dir).is_err() {
        return false;
    }
    Command::new("/usr/bin/openssl")
        .env_clear()
        .current_dir(dir)
        .args([
            "req",
            "-x509",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:P-256",
            "-nodes",
            "-keyout",
            "tls.key",
            "-out",
            "tls.crt",
            "-days",
            "7",
            "-subj",
            "/CN=localhost",
            "-addext",
            "subjectAltName=IP:127.0.0.1,DNS:localhost",
            "-addext",
            "basicConstraints=critical,CA:FALSE",
            "-addext",
            "extendedKeyUsage=serverAuth",
        ])
        .status()
        .is_ok_and(|s| s.success())
}

fn main() -> ExitCode {
    let raw: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = raw.iter().map(String::as_str).collect();
    match args.as_slice() {
        #[cfg(unix)]
        ["certificate", dir] if certificate(Path::new(dir)) => ExitCode::SUCCESS,
        ["serve", _, _] => provider::run(
            concat!(include_str!("sealed.cjs"), "\n", include_str!("vault.cjs")),
            &args,
            true,
        ),
        _ => {
            eprintln!("foxforge-vault certificate NEW_DIR | serve DB TLS_DIR < bootstrap.json");
            ExitCode::FAILURE
        }
    }
}
