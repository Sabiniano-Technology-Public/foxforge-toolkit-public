# Disposable platform lab

Use this optional companion when a [platform observation](platform.md) is insufficient to exercise a native operation. Each action works on a newly generated sample with a fixed name. There is no option to select a host resource, cloud account, signing identity, existing image, host package database, executable or script.

```sh
cargo build --offline --locked --features adapter-lab --bin foxforge-lab
lab=./target/debug/foxforge-lab
umask 077
parent=$(mktemp -d)
"$lab" image "$(cd "$parent" && pwd -P)"
```

The command creates one private `foxforge-lab` child and refuses an existing child. Use a separate temporary parent for each run. The parent must be a trusted, private local directory with an absolute canonical path containing only ASCII letters, digits, slashes, dots, underscores and hyphens. Never use a shared writable parent. Only Unix platforms with a non-root account are supported. Use trusted providers on a clean absolute PATH. Client input is closed, HOME and TMPDIR point into the lab and credentials from the invoking environment are not forwarded. Native binaries remain trusted software. Environment isolation cannot confine a compromised provider.

| Action | Operation | Native tools and boundary |
| --- | --- | --- |
| `sign` | Generate a text file, ad-hoc sign it without a timestamp service, verify its signature and compare the content. | macOS codesign. Uses no identity or private key. Requires storage that supports signing metadata. Ad-hoc signing gives no publisher trust. |
| `repo` | Build a script-free package and generate flat Packages and Release files with byte sizes and SHA-256 digests. | dpkg-deb and sha256sum. The local repository is unsigned. No apt sources, trust settings or installed packages are changed. |
| `vm` | Define a diskless domain in memory, check it is shut off and undefine it in the same connection. | virsh with the [libvirt test driver](https://www.libvirt.org/uri.html) at `test:///default`. No connection to a system hypervisor. |
| `image` | Build an uncompressed Linux amd64 OCI layout with one data file, numeric non-root ownership and no start command. Verify each digest again after placing the blob. | GNU tar and sha256sum. No image pulls, pushes, registry credentials, mounts or execution. |
| `policy` | Compile a standalone SELinux module limited to a sample type. Require a nonempty compiled result. | checkmodule. Never loads a module or changes enforcement. |
| `freebsd` | Expand a jail configuration with networking disabled, parse a deny-all PF file and request a ZFS pool layout using one disposable 128 MiB sparse file. | jail in listing mode, pfctl in syntax-check mode and [zpool create in dry-run mode](https://openzfs.github.io/openzfs-docs/man/8/zpool-create.8.html). No jail activation, packet filter changes or pool creation. Do not elevate if inspection is denied. |
| `cache` | Add a text file to an isolated [Nix store](https://nix.dev/manual/nix/2.28/store/types/local-store.html) and copy its path to a local file cache. Check the store contents, cache prefix, matching path and referenced archive presence. | Nix with the nix-command interface and offline mode. No daemon store writes, remote substituters or cache trust changes. The check does not authenticate cache contents. |

The lab does not add dependencies to Cargo or redistribute native clients. Install only the native tools appropriate to the selected lab under your organization's license policy. Tool availability and command details vary by platform version.

## Interpret results

All results have `authorized` set to false. Exit 0 requests review of the generated artifacts. Exit 1 means a client signaled failure. Exit 2 indicates missing tools, a timeout, incomplete output or missing artifacts. Exit 64 rejects a bad invocation or unsafe workspace. The timeout is 30 seconds per direct client. Client stdout is capped at 64 KiB and neither output stream is echoed. Tool diagnostics remain private and the result cannot prove that no warnings occurred.

On success or failure, inspect and discard the isolated directory when no longer needed. An interrupted action may leave partial outputs. The adapter never deletes existing artifacts or automatically retries. Never register a lab image or unsigned repository as trusted.

[Tests](../tests/lab-adapter.py) use private temporary directories, fixed command shims, synthetic metadata and real local artifact writes. They parse the OCI JSON, verify descriptor hashes, inspect tar contents and check repository checksums independently. Missing tools, failed stages, incomplete lifecycle evidence, reused destinations and symlinked parents are covered. These tests do not establish real macOS signing, Nix store compatibility, SELinux compilation or FreeBSD permissions on a target machine.

The Linux suite also builds and reopens a real local Debian package and OCI layout. It requires dpkg-deb, GNU tar and sha256sum under the standard system paths. The artifacts remain in a temporary directory for the duration of the test. Nothing is installed or started.
