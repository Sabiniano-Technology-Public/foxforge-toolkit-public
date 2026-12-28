//! Linux TPM 2.0 companion. No provisioning, persistent handle changes or key output on stdout.
#![forbid(unsafe_code)]

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

const PARENT: &str = "0x81000001";
const AK: &str = "0x81010002";
const BANK: &str = "sha256:0,2,7";
const BAD: &str = "TPM operation failed, evidence invalid or local policy mismatch";
type Checked<T> = io::Result<T>;

fn require(ok: bool) -> Checked<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(BAD))
    }
}

fn mkdir(path: &Path) -> Checked<()> {
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    builder.mode(0o700);
    builder.create(path)
}

fn save(path: &Path, data: &[u8]) -> Checked<()> {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    options.mode(0o600);
    let mut out = options.write(true).create_new(true).open(path)?;
    out.write_all(data)?;
    out.sync_all()
}

fn read(path: &Path, limit: usize) -> Checked<Vec<u8>> {
    let info = fs::symlink_metadata(path)?;
    require(info.is_file() && info.len() <= limit as u64)?;
    let mut data = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)?;
    require(!data.is_empty() && data.len() <= limit)?;
    Ok(data)
}

fn trusted(key: &str) -> Checked<PathBuf> {
    let dir = PathBuf::from(std::env::var_os(key).unwrap_or_default());
    require(dir.is_absolute() && dir.is_dir() && !dir.is_symlink())?;
    #[cfg(unix)]
    require(dir.metadata()?.permissions().mode() & 0o022 == 0)?;
    Ok(dir)
}

fn pin(name: &str, limit: usize) -> Checked<Vec<u8>> {
    let path = trusted("FOXFORGE_TPM_POLICY")?.join(name);
    #[cfg(unix)]
    require(path.metadata()?.permissions().mode() & 0o022 == 0)?;
    read(&path, limit)
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Scratch {
    fn new() -> Checked<Self> {
        let id = std::process::id();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("foxforge-tpm-{id}-{now}"));
        mkdir(&dir)?;
        Ok(Self(dir))
    }

    fn stage(&self, name: &str, value: &[u8]) -> Checked<()> {
        save(&self.0.join(name), value)
    }

    fn tool(&self, name: &str, args: &[&str], input: &[u8]) -> Checked<Vec<u8>> {
        let binary = trusted("FOXFORGE_TPM_TOOLS")?.join(format!("tpm2_{name}"));
        let mut command = Command::new(binary);
        command.current_dir(&self.0).env_clear();
        if name != "checkquote" {
            command.env("TPM2TOOLS_TCTI", "device:/dev/tpmrm0");
        }
        let mut child = command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let sent = child.stdin.take().unwrap().write_all(input);
        let result = child.wait_with_output()?;
        sent?;
        require(result.status.success())?;
        Ok(result.stdout)
    }

    fn policy(&self) -> Checked<Vec<u8>> {
        let pcr = pin("pcr.bin", 96)?;
        require(pcr.len() == 96)?;
        self.stage("pcr.bin", &pcr)?;
        Ok(pcr)
    }

    fn parent(&self) -> Checked<Vec<u8>> {
        let expected = pin("parent.name", 34)?;
        require(expected.len() == 34 && expected.starts_with(&[0, 11]))?;
        self.tool("readpublic", &["-c", PARENT, "-n", "name"], &[])?;
        require(read(&self.0.join("name"), 34)? == expected)?;
        let expected = self.policy()?;
        self.tool("pcrread", &["-o", "current", BANK], &[])?;
        require(read(&self.0.join("current"), 96)? == expected)?;
        let policy = ["--policy-pcr", "-l", BANK, "-f", "pcr.bin", "-L", "pol"];
        self.tool("createpolicy", &policy, &[])?;
        let digest = read(&self.0.join("pol"), 32)?;
        require(digest.len() == 32)?;
        Ok(digest)
    }

    fn seal(&self, dest: &Path) -> Checked<()> {
        require(!io::stdin().is_terminal() && !dest.exists())?;
        let mut key = Vec::new();
        io::stdin().lock().take(33).read_to_end(&mut key)?;
        require(key.len() == 32)?;
        let digest = self.parent()?;
        let args = [
            "-C", PARENT, "-i", "-", "-L", "pol", "-u", "pub", "-r", "priv",
        ];
        let result = self.tool("create", &args, &key);
        key.fill(0);
        result?;
        let public = read(&self.0.join("pub"), 4096)?;
        check_object(&public, &digest)?;
        let private = read(&self.0.join("priv"), 4096)?;
        mkdir(dest)?;
        save(&dest.join("pub"), &public)?;
        save(&dest.join("priv"), &private)
    }

    fn recover(&self, source: &Path, dest: &Path) -> Checked<()> {
        require(!dest.exists())?;
        let public = read(&source.join("pub"), 4096)?;
        check_object(&public, &self.parent()?)?;
        self.stage("pub", &public)?;
        self.stage("priv", &read(&source.join("priv"), 4096)?)?;
        let args = ["-C", PARENT, "-u", "pub", "-r", "priv", "-c", "key.ctx"];
        self.tool("load", &args, &[])?;
        let mut key = self.tool("unseal", &["-c", "key.ctx", "-p", "pcr:sha256:0,2,7"], &[])?;
        require(key.len() == 32)?;
        let result = save(dest, &key);
        key.fill(0);
        result
    }

    fn attest(&self, challenge: &Path, evidence: &Path, verify: bool) -> Checked<()> {
        let nonce = read(&challenge.join("nonce"), 32)?;
        require(nonce.len() == 32 && nonce.iter().any(|n| *n != 0))?;
        self.stage("nonce", &nonce)?;
        let mut args = vec!["-g", "sha256", "-l", BANK, "-q", "nonce"];
        args.extend(["-m", "quote", "-s", "sig"]);
        if verify {
            let age = challenge.join("nonce").metadata()?.modified()?;
            require(age.elapsed().map_err(io::Error::other)? <= Duration::from_secs(300))?;
            require(!challenge.join("used").exists())?;
            self.policy()?;
            self.stage("ak.pem", &pin("ak.pem", 8192)?)?;
            self.stage("quote", &read(&evidence.join("quote"), 4096)?)?;
            self.stage("sig", &read(&evidence.join("sig"), 1024)?)?;
        } else {
            require(!evidence.exists())?;
            args.extend(["-c", AK]);
            self.tool("quote", &args, &[])?;
        }
        let message = read(&self.0.join("quote"), 4096)?;
        let signature = read(&self.0.join("sig"), 1024)?;
        check_quote(&message, &nonce)?;
        require(matches!(signature.as_slice(), [0, 20 | 22 | 24, 0, 11, ..]))?;
        if verify {
            args.extend(["-u", "ak.pem", "-f", "pcr.bin"]);
            self.tool("checkquote", &args, &[])?;
            save(&challenge.join("used"), b"verified\n")
        } else {
            mkdir(evidence)?;
            save(&evidence.join("quote"), &message)?;
            save(&evidence.join("sig"), &signature)
        }
    }
}

// TPM2B_PUBLIC with a SHA-256 keyed-hash object and no password bypass.
fn check_object(blob: &[u8], digest: &[u8]) -> Checked<()> {
    require(blob.len() >= 46)?;
    let len = u16::from_be_bytes([blob[0], blob[1]]) as usize;
    let flags = u32::from_be_bytes(blob[6..10].try_into().unwrap());
    require(
        len + 2 == blob.len()
            && blob[2..6] == [0, 8, 0, 11]
            && flags & 0x52 == 0x12
            && blob[10..12] == [0, 32]
            && &blob[12..44] == digest
            && blob[44..46] == [0, 16],
    )
}

// A TPMS_ATTEST quote with a SHA-256 qualified signer, one bank and a 32-byte digest.
// Check the signed PCR selection itself as well as the external verifier's digest check.
fn check_quote(message: &[u8], nonce: &[u8]) -> Checked<()> {
    require(
        message.len() == 145
            && message[..10] == [255, 84, 67, 71, 128, 24, 0, 34, 0, 11]
            && message[42..44] == [0, 32]
            && &message[44..76] == nonce
            && message[101..113] == [0, 0, 0, 1, 0, 11, 3, 133, 0, 0, 0, 32],
    )
}

fn challenge(path: &Path) -> Checked<()> {
    let mut nonce = [0; 32];
    File::open("/dev/urandom")?.read_exact(&mut nonce)?;
    mkdir(path)?;
    save(&path.join("nonce"), &nonce)
}

fn run(args: &[&str]) -> Checked<()> {
    require(cfg!(target_os = "linux"))?;
    let scratch = Scratch::new()?;
    match args {
        ["challenge", path] => challenge(Path::new(path)),
        ["seal", dest] => scratch.seal(Path::new(dest)),
        ["recover", src, dest] => scratch.recover(Path::new(src), Path::new(dest)),
        [op @ ("quote" | "verify"), request, evidence] => {
            scratch.attest(Path::new(request), Path::new(evidence), *op == "verify")
        }
        _ => Err(io::Error::other(BAD)),
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if run(&args).is_err() {
        eprintln!("{BAD}");
        return ExitCode::from(64);
    }
    println!(
        r#"{{"schema":"foxforge.tpm.v1","operation":"{}","authorized":false,"decision":"review_required"}}"#,
        args[0]
    );
    ExitCode::SUCCESS
}
