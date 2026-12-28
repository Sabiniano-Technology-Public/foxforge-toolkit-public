//! Fixed query definitions and bounded, noninteractive process transport.
use super::{Result, INVALID, UNAVAILABLE, USAGE};
use std::env;
use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const SERVICES: &str =
    "$ErrorActionPreference='Stop'; Get-Service | ForEach-Object { [string]$_.Status }";
const DEVICES: &str = concat!(
    "$ErrorActionPreference='Stop'; Get-PnpDevice -PresentOnly",
    " | ForEach-Object { [string]$_.Status }"
);
const BUILD: &str =
    "$ErrorActionPreference='Stop'; (Get-CimInstance Win32_OperatingSystem).BuildNumber";
const MAX_BYTES: u64 = 8 * 1024 * 1024;

// Only the literal strings below can reach the client, including PowerShell.
#[rustfmt::skip]
pub fn query(name: &str) -> Result<&'static [&'static str]> {
    Ok(match name {
        "win-services" => &["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", SERVICES],
        "win-devices" => &["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", DEVICES],
        "win-build" => &["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", BUILD],
        "mac-keychains" => &["security", "list-keychains", "-d", "user"],
        "mac-signature" => &["codesign", "--verify", "--strict", "/System/Applications/Calculator.app"],
        "mac-version" => &["sw_vers", "-productVersion"],
        "arch-packages" => &["pacman", "-Qk"],
        "wayland-outputs" => &["wayland-info"],
        "arch-snapshots" => &["snapper", "--csvout", "--no-headers", "list", "--columns", "number"],
        "debian-packages" => &["dpkg-query", "-W", "--showformat=${db:Status-Status}\\n"],
        "debian-repos" => &["apt-cache", "-o", "Dir::Cache::pkgcache=", "-o", "Dir::Cache::srcpkgcache=", "policy"],
        "debian-vms" => &["virsh", "--readonly", "--connect", "qemu:///system", "list", "--id", "--state-running"],
        "rhel-images" => &["ostree", "admin", "status"],
        "rhel-policy" => &["getenforce"],
        "freebsd-jails" => &["jls", "jid"],
        "freebsd-pf" => &["pfctl", "-s", "info"],
        "freebsd-pools" => &["zpool", "list", "-H", "-o", "health"],
        "nix-eval" => &["nix-instantiate", "--eval", "--strict", "--expr", "builtins.currentSystem"],
        "nix-store" => &["nix-store", "--query", "--requisites", "/run/current-system"],
        "nix-caches" => &["nix", "--extra-experimental-features", "nix-command", "config", "show", "substituters"],
        "minix-runtime" => &["foxforge-minix-probe"],
        _ => return Err(USAGE),
    })
}

pub fn read(source: impl Read) -> Result<String> {
    let mut text = String::new();
    source
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|_| INVALID)?;
    if text.len() as u64 > MAX_BYTES || (!text.is_empty() && !text.ends_with('\n')) {
        return Err(INVALID);
    }
    let raw = text.replace("\r\n", "\n");
    if raw
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(INVALID);
    }
    Ok(raw)
}

pub fn collect(argv: &[&str], seconds: u64) -> Result<String> {
    let path = env::var_os("PATH").ok_or(UNAVAILABLE)?;
    let dirs: Vec<_> = env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .collect();
    let program = dirs
        .iter()
        .map(|p| p.join(argv[0]))
        .find(|p| p.is_file())
        .ok_or(UNAVAILABLE)?;
    let mut cmd = Command::new(program);
    cmd.args(&argv[1..])
        .env_clear()
        .env("PATH", env::join_paths(dirs).map_err(|_| UNAVAILABLE)?)
        .env("LC_ALL", "C")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for key in ["HOME", "USERPROFILE", "SystemRoot"] {
        if let Some(value) = env::var_os(key) {
            cmd.env(key, value);
        }
    }
    if argv[0] == "wayland-info" {
        for key in ["XDG_RUNTIME_DIR", "WAYLAND_DISPLAY"] {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
    }
    let mut child = cmd.spawn().map_err(|_| UNAVAILABLE)?;
    let result = (|| {
        let out = child.stdout.take().ok_or(UNAVAILABLE)?;
        let mut err = child.stderr.take().ok_or(UNAVAILABLE)?;
        let output = thread::Builder::new()
            .spawn(move || read(out))
            .map_err(|_| UNAVAILABLE)?;
        let quiet = thread::Builder::new()
            .spawn(move || matches!(err.read(&mut [0]), Ok(0)))
            .map_err(|_| UNAVAILABLE)?;
        let deadline = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < deadline {
            if let Some(status) = child.try_wait().map_err(|_| UNAVAILABLE)? {
                if !status.success() {
                    return Err(UNAVAILABLE);
                }
                if output.is_finished() && quiet.is_finished() {
                    if !quiet.join().map_err(|_| UNAVAILABLE)? {
                        return Err(UNAVAILABLE);
                    }
                    return output.join().map_err(|_| UNAVAILABLE)?;
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        Err(UNAVAILABLE)
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}
