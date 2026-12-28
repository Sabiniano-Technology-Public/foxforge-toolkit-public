//! Execute only the embedded provider on a trusted Node 24 installation.
use std::io::{self, IsTerminal};
use std::process::{Command, ExitCode, Stdio};

pub fn command(script: &str, args: &[&str], pipe: bool) -> Option<Command> {
    if pipe && io::stdin().is_terminal() {
        return None;
    }
    let Some(node) = std::env::var_os("PATH").and_then(|path| {
        let name = format!("node{}", std::env::consts::EXE_SUFFIX);
        std::env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(&name))
            .find(|file| file.is_file())
    }) else {
        eprintln!("Node.js 24 unavailable");
        return None;
    };
    let input = if pipe {
        Stdio::inherit()
    } else {
        Stdio::null()
    };
    let mut provider = Command::new(node);
    provider
        .env_clear()
        .args(["--disable-warning=ExperimentalWarning", "-e", script, "--"])
        .args(args)
        .stdin(input)
        .stderr(Stdio::null());
    Some(provider)
}

pub fn run(script: &str, args: &[&str], pipe: bool) -> ExitCode {
    let Some(mut provider) = command(script, args, pipe) else {
        return ExitCode::FAILURE;
    };
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let _ = provider.exec();
        ExitCode::FAILURE
    }
    #[cfg(not(unix))]
    match provider.status().ok().and_then(|status| status.code()) {
        Some(0) => ExitCode::SUCCESS,
        Some(2) => ExitCode::from(2),
        _ => ExitCode::FAILURE,
    }
}
