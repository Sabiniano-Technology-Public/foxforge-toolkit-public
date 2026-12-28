//! Deterministic, script-free documentation packages. Only select inside a private stage.
use super::{native, number, projection::Summary, Result, INVALID, UNAVAILABLE, USAGE};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

const DOC: &str = "usr/share/doc/foxforge-evidence/observation.txt";

fn tar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut archive = Vec::new();
    for &(path, payload) in entries {
        // All names are compile-time constants under 100 bytes.
        let mut header = [0u8; 512];
        header[..path.len()].copy_from_slice(path.as_bytes());
        header[100..124].copy_from_slice(b"0000644\x000000000\x000000000\x00");
        header[124..135].copy_from_slice(format!("{:011o}", payload.len()).as_bytes());
        header[136..147].fill(b'0');
        header[148..156].fill(b' ');
        header[156] = b'0';
        header[257..265].copy_from_slice(b"ustar\x0000");
        let checksum: u32 = header.iter().map(|&b| u32::from(b)).sum();
        header[148..154].copy_from_slice(format!("{checksum:06o}").as_bytes());
        header[154] = 0;
        archive.extend(header);
        archive.extend(payload);
        archive.resize(archive.len().next_multiple_of(512), 0);
    }
    archive.resize(archive.len() + 1024, 0);
    archive
}

fn member(archive: &mut Vec<u8>, name: &str, payload: &[u8]) {
    let header = format!(
        "{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
        name,
        0,
        0,
        0,
        "100644",
        payload.len()
    );
    archive.extend(header.as_bytes());
    archive.extend(payload);
    if payload.len() % 2 != 0 {
        archive.push(b'\n');
    }
}

fn build(kind: &str, version: usize, payload: &[u8]) -> Result<(&'static str, Vec<u8>)> {
    match kind {
        "arch-package" => {
            let info = format!(
                concat!(
                    "pkgname = foxforge-evidence\npkgbase = foxforge-evidence\npkgver = {}-1\n",
                    "pkgdesc = Local observation\nurl = https://example.invalid/\n",
                    "builddate = 1\npackager = Local <local@example.invalid>\nsize = {}\narch = any\n"
                ),
                version,
                payload.len()
            );
            Ok((
                "pkg.tar",
                tar(&[(".PKGINFO", info.as_bytes()), (DOC, payload)]),
            ))
        }
        "debian-package" => {
            let control = format!(
                concat!(
                    "Package: foxforge-evidence\nVersion: {}-1\nArchitecture: all\n",
                    "Maintainer: Local <local@example.invalid>\nDescription: Local observation\n"
                ),
                version
            );
            let mut archive = b"!<arch>\n".to_vec();
            member(&mut archive, "debian-binary", b"2.0\n");
            member(
                &mut archive,
                "control.tar",
                &tar(&[("./control", control.as_bytes())]),
            );
            member(&mut archive, "data.tar", &tar(&[(DOC, payload)]));
            Ok(("deb", archive))
        }
        _ => Err(USAGE),
    }
}

fn load(path: &Path, max: usize) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path).map_err(|_| UNAVAILABLE)?;
    if !meta.is_file() || meta.len() > max as u64 {
        return Err(INVALID);
    }
    let mut data = Vec::new();
    File::open(path)
        .and_then(|f| f.take(max as u64 + 1).read_to_end(&mut data))
        .map_err(|_| UNAVAILABLE)?;
    Ok(data)
}

fn save(file: &mut File, data: &[u8]) -> Result<()> {
    file.write_all(data)
        .and_then(|_| file.sync_all())
        .map_err(|_| UNAVAILABLE)
}

pub fn select(mode: &str, kind: &str, revision: &str, directory: &str) -> Result<Summary> {
    let version = number(revision, 999_999)?;
    let root = Path::new(directory);
    if !root.is_absolute() || !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir()) {
        return Err(USAGE);
    }
    let input = native::read(io::stdin())?;
    if input.trim().is_empty() || input.len() > 65536 {
        return Err(INVALID);
    }
    let (suffix, archive) = build(kind, version, input.as_bytes())?;
    let target = root.join(format!("foxforge-evidence-{revision}.{suffix}"));
    let selected = root.join(format!("foxforge-{suffix}.selected"));
    let pending = root.join(format!("foxforge-{suffix}.pending"));
    let mut marker = File::create_new(&pending).map_err(|_| UNAVAILABLE)?;
    let result = (|| {
        let current = match fs::symlink_metadata(&selected) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
            _ => {
                let raw = load(&selected, 64)?;
                let value = std::str::from_utf8(&raw).map_err(|_| INVALID)?;
                let id = value.strip_prefix("foxforge-v1 ").ok_or(INVALID)?;
                number(id, 999_999)?
            }
        };
        match mode {
            "--stage" if version > current => {
                let mut file = File::create_new(&target).map_err(|_| UNAVAILABLE)?;
                save(&mut file, &archive)?;
            }
            // Rebuild from independently supplied evidence before selecting older bytes.
            "--rollback" if version < current && load(&target, archive.len())? == archive => {}
            _ => return Err(INVALID),
        }
        save(&mut marker, format!("foxforge-v1 {revision}").as_bytes())?;
        drop(marker);
        fs::rename(&pending, &selected).map_err(|_| UNAVAILABLE)?;
        Ok(Summary {
            rows: 1,
            version: version as u32,
            ..Summary::default()
        })
    })();
    if result.is_err() {
        let _ = fs::remove_file(pending);
    }
    result
}
