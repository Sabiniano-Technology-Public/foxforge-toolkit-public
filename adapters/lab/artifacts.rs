//! Local file repository, OCI layout and private Nix binary cache.
use super::{read, require, save, size, tool, Missing, Result, LIMIT, SAMPLE};
use std::fs;

fn digest(file: &str) -> Result<String> {
    let output = tool("sha256sum", &[file])?;
    let (hash, name) = output.trim_end().split_once("  ").ok_or(Missing)?;
    require(hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && name == file)?;
    Ok(hash.to_owned())
}

pub fn repository() -> Result<()> {
    const PKG: &str = "foxforge-lab_1_all.deb";
    const CONTROL: &str = concat!(
        "Package: foxforge-lab\nVersion: 1\nArchitecture: all\n",
        "Maintainer: Lab <lab@example.invalid>\nDescription: Disposable local sample\n"
    );
    fs::create_dir_all("root/DEBIAN").map_err(|_| Missing)?;
    fs::create_dir_all("root/usr/share/doc/foxforge-lab").map_err(|_| Missing)?;
    save("root/DEBIAN/control", CONTROL)?;
    save("root/usr/share/doc/foxforge-lab/sample.txt", SAMPLE)?;
    tool("dpkg-deb", &["--build", "--root-owner-group", "root", PKG])?;
    let name = tool("dpkg-deb", &["--field", PKG, "Package"])?;
    require(name.trim() == "foxforge-lab")?;
    let length = size(PKG, LIMIT)?;
    let sha = digest(PKG)?;
    let index = format!("{CONTROL}Filename: ./{PKG}\nSize: {length}\nSHA256: {sha}\n\n");
    save("Packages", &index)?;
    let sha = digest("Packages")?;
    let release = format!(
        "Origin: FoxForge Lab\nLabel: foxforge-lab\nSHA256:\n {sha} {} Packages\n",
        index.len()
    );
    save("Release", &release)
}

fn blob(file: &str) -> Result<(String, u64)> {
    let bytes = size(file, LIMIT)?;
    let hash = digest(file)?;
    let local = format!("blobs/sha256/{hash}");
    fs::rename(file, &local).map_err(|_| Missing)?;
    require(digest(&local)? == hash)?;
    Ok((hash, bytes))
}

pub fn image() -> Result<()> {
    fs::create_dir_all("blobs/sha256").map_err(|_| Missing)?;
    save("sample.txt", SAMPLE)?;
    // A single ordinary file, no executables, mounts, image pull or container start.
    let args = [
        "--format=ustar",
        "--create",
        "--file=layer.tar",
        "--owner=65534",
        "--group=65534",
        "--numeric-owner",
        "--mtime=@1",
        "sample.txt",
    ];
    tool("tar", &args)?;
    let listed = tool("tar", &["--list", "--file=layer.tar"])?;
    require(listed == "sample.txt\n")?;
    let (layer, len) = blob("layer.tar")?;
    let config = format!(
        concat!(
            r#"{{"architecture":"amd64","os":"linux","config":{{"User":"65534:65534"}},"#,
            r#""rootfs":{{"type":"layers","diff_ids":["sha256:{}"]}}}}"#
        ),
        layer
    );
    save("config.json", &config)?;
    let (config_hash, config_len) = blob("config.json")?;
    let manifest = format!(
        concat!(
            r#"{{"schemaVersion":2,"mediaType":"application/vnd.oci.image.manifest.v1+json","#,
            r#""config":{{"mediaType":"application/vnd.oci.image.config.v1+json","#,
            r#""digest":"sha256:{}","size":{}}},"layers":[{{"#,
            r#""mediaType":"application/vnd.oci.image.layer.v1.tar","#,
            r#""digest":"sha256:{}","size":{}}}]}}"#
        ),
        config_hash, config_len, layer, len
    );
    save("manifest.json", &manifest)?;
    let (hash, length) = blob("manifest.json")?;
    let index = format!(
        concat!(
            r#"{{"schemaVersion":2,"manifests":[{{"#,
            r#""mediaType":"application/vnd.oci.image.manifest.v1+json","#,
            r#""digest":"sha256:{}","size":{},"annotations":{{"#,
            r#""org.opencontainers.image.ref.name":"foxforge-lab"}}}}]}}"#
        ),
        hash, length
    );
    save("oci-layout", r#"{"imageLayoutVersion":"1.0.0"}"#)?;
    save("index.json", &index)
}

pub fn cache(root: &str) -> Result<()> {
    save("sample.txt", SAMPLE)?;
    fs::create_dir("store").map_err(|_| Missing)?;
    fs::create_dir("cache").map_err(|_| Missing)?;
    let store = format!("{root}/store");
    let url = format!("file://{root}/cache");
    let base = [
        "--offline",
        "--extra-experimental-features",
        "nix-command",
        "--store",
        &store,
    ];
    let add = [base.as_slice(), &["store", "add", "sample.txt"]].concat();
    let result = tool("nix", &add)?;
    let path = result.trim();
    let hash = path
        .strip_prefix("/nix/store/")
        .and_then(|s| s.strip_suffix("-sample.txt"))
        .ok_or(Missing)?;
    require(
        hash.len() == 32
            && hash
                .bytes()
                .all(|b| b"0123456789abcdfghijklmnpqrsvwxyz".contains(&b)),
    )?;
    require(read(&format!("{store}{path}"))? == SAMPLE)?;
    let copy = [base.as_slice(), &["copy", "--to", &url, path]].concat();
    tool("nix", &copy)?;
    let info = read("cache/nix-cache-info")?;
    require(info.lines().any(|line| line == "StoreDir: /nix/store"))?;
    let nar = read(&format!("cache/{hash}.narinfo"))?;
    let mut url = None;
    let mut origin = None;
    for entry in nar.lines() {
        if let Some(path) = entry.strip_prefix("StorePath: ") {
            require(origin.replace(path).is_none())?;
        }
        if let Some(file) = entry.strip_prefix("URL: nar/") {
            require(url.replace(file).is_none())?;
        }
    }
    require(origin == Some(path))?;
    let file = url.ok_or(Missing)?;
    require(file.contains(".nar") && file.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.'))?;
    size(&format!("cache/nar/{file}"), LIMIT)?;
    Ok(())
}
