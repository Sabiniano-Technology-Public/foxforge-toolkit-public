//! Disposable platform workflows. New, private workspace only. Never install on a host.
#![forbid(unsafe_code)]

#[path = "lab/artifacts.rs"]
mod artifacts;

use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const USAGE: &str = "foxforge-lab sign|repo|vm|image|policy|freebsd|cache ABSOLUTE_PARENT";
const NAME: &str = "foxforge-lab";
const SAMPLE: &str = "FoxForge disposable observation\n";
const LIMIT: u64 = 65_536;
type Result<T> = std::result::Result<T, Failure>;

#[derive(Debug)]
enum Failure {
    Invalid,
    Missing,
    Blocked,
}

use Failure::{Blocked, Invalid, Missing};

fn require(condition: bool) -> Result<()> {
    condition.then_some(()).ok_or(Missing)
}

#[cfg(unix)]
fn workspace(path: &str) -> Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};

    let parent = Path::new(path);
    if !parent.is_absolute()
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        || parent.canonicalize().map_err(|_| Invalid)? != parent
        || !parent.is_dir()
    {
        return Err(Invalid);
    }
    let dir = parent.join(NAME);
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .map_err(|_| Invalid)?;
    if fs::symlink_metadata(&dir).map_err(|_| Invalid)?.uid() == 0 {
        let _ = fs::remove_dir(&dir);
        return Err(Invalid);
    }
    Ok(dir)
}

#[cfg(not(unix))]
fn workspace(_: &str) -> Result<PathBuf> {
    Err(Invalid)
}

fn save(name: &str, contents: &str) -> Result<()> {
    File::create_new(name)
        .and_then(|mut file| file.write_all(contents.as_bytes()))
        .map_err(|_| Missing)
}

fn size(name: &str, max: u64) -> Result<u64> {
    let meta = fs::symlink_metadata(name).map_err(|_| Missing)?;
    require(meta.is_file() && meta.len() > 0 && meta.len() <= max)?;
    Ok(meta.len())
}

fn read(name: &str) -> Result<String> {
    size(name, LIMIT)?;
    fs::read_to_string(name).map_err(|_| Missing)
}

// Trusted binaries from absolute PATH entries. No shell, no inherited session.
fn tool(name: &str, args: &[&str]) -> Result<String> {
    let path = env::var_os("PATH").ok_or(Missing)?;
    let dirs: Vec<_> = env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .collect();
    let program = dirs
        .iter()
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
        .ok_or(Missing)?;
    let here = env::current_dir().map_err(|_| Missing)?;
    let mut child = Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", env::join_paths(dirs).map_err(|_| Invalid)?)
        .env("HOME", &here)
        .env("TMPDIR", &here)
        .env("NIX_CONF_DIR", &here)
        .env("NIX_CONFIG", "substituters =\nbuild-users-group =")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Missing)?;
    let result = (|| {
        let pipe = child.stdout.take().ok_or(Missing)?;
        let reader = thread::Builder::new()
            .spawn(move || {
                let mut out = String::new();
                pipe.take(LIMIT + 1)
                    .read_to_string(&mut out)
                    .map_err(|_| Missing)?;
                require(out.len() <= LIMIT as usize)?;
                Ok(out)
            })
            .map_err(|_| Missing)?;
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            if let Some(status) = child.try_wait().map_err(|_| Missing)? {
                if !status.success() {
                    return Err(Blocked);
                }
                if reader.is_finished() {
                    return reader.join().map_err(|_| Missing)?;
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        Err(Missing)
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn sign() -> Result<()> {
    save("sample.txt", SAMPLE)?;
    let args = [
        "--sign",
        "-",
        "--identifier",
        "org.example.foxforge.lab",
        "--timestamp=none",
        "sample.txt",
    ];
    tool("codesign", &args)?;
    tool("codesign", &["--verify", "--strict", "sample.txt"])?;
    require(read("sample.txt")? == SAMPLE)
}

fn vm() -> Result<()> {
    save(
        "domain.xml",
        concat!(
            "<domain type='test'><name>foxforge-lab</name><memory unit='KiB'>65536</memory>",
            "<vcpu>1</vcpu><os><type>hvm</type></os></domain>\n"
        ),
    )?;
    // A single connection keeps the in-memory test driver alive across commands.
    let batch = "define domain.xml; domstate foxforge-lab; undefine foxforge-lab";
    let response = tool("virsh", &["--connect", "test:///default", batch])?;
    let lines: Vec<_> = response.lines().filter(|s| !s.is_empty()).collect();
    require(matches!(
        lines.as_slice(),
        [first, "shut off", last]
            if first.contains("foxforge-lab") && first.contains("defined from")
            && last.contains("foxforge-lab") && last.contains("undefined")
    ))
}

fn policy() -> Result<()> {
    save(
        "foxforge_lab.te",
        concat!(
            "module foxforge_lab 1.0;\nrequire { class file { read }; }\n",
            "type foxforge_lab_t;\nallow foxforge_lab_t self:file read;\n"
        ),
    )?;
    let args = ["-M", "-m", "-o", "foxforge_lab.mod", "foxforge_lab.te"];
    tool("checkmodule", &args)?;
    size("foxforge_lab.mod", LIMIT)?;
    Ok(())
}

fn freebsd(dir: &str) -> Result<()> {
    fs::create_dir("jail-root").map_err(|_| Missing)?;
    let config =
        format!("foxforge-lab {{ path = \"{dir}/jail-root\"; ip4 = disable; ip6 = disable; }}\n");
    save("jail.conf", &config)?;
    let listed = tool("jail", &["-f", "jail.conf", "-e", "|"])?;
    require(listed.contains(NAME) && listed.contains("jail-root"))?;
    save("pf.conf", "block all\n")?;
    tool("pfctl", &["-n", "-f", "pf.conf"])?;
    File::create_new("vdev")
        .and_then(|file| file.set_len(128 * 1024 * 1024))
        .map_err(|_| Missing)?;
    let device = format!("{dir}/vdev");
    let plan = tool("zpool", &["create", "-n", "-m", "none", NAME, &device])?;
    require(plan.contains(NAME) && plan.contains(&device))
}

fn run() -> Result<u8> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [action, parent] = args.as_slice() else {
        return Err(Invalid);
    };
    let action = action.to_str().ok_or(Invalid)?;
    match action {
        "sign" | "repo" | "vm" | "image" | "policy" | "freebsd" | "cache" => {}
        _ => return Err(Invalid),
    }
    let dir = workspace(parent.to_str().ok_or(Invalid)?)?;
    env::set_current_dir(&dir).map_err(|_| Invalid)?;
    let root = dir.to_str().ok_or(Invalid)?;
    let outcome = match action {
        "sign" => sign(),
        "repo" => artifacts::repository(),
        "vm" => vm(),
        "image" => artifacts::image(),
        "policy" => policy(),
        "freebsd" => freebsd(root),
        "cache" => artifacts::cache(root),
        _ => return Err(Invalid),
    };
    let (decision, code) = match outcome {
        Ok(()) => ("review_required", 0),
        Err(Missing) => ("hold", 2),
        Err(Blocked) => ("blocked", 1),
        Err(Invalid) => return Err(Invalid),
    };
    writeln!(
        io::stdout().lock(),
        r#"{{"schema":"foxforge.lab.v1","action":"{action}","decision":"{decision}","authorized":false}}"#
    )
    .map_err(|_| Invalid)?;
    Ok(code)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(_) => {
            let _ = writeln!(io::stderr().lock(), "{USAGE}");
            ExitCode::from(64)
        }
    }
}
