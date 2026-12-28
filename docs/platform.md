# Native platform checks and local package staging

The optional `foxforge-platform` binary performs one fixed query at a time. Build it separately. The default [inventory importer](inventory.md) still accepts saved evidence without starting clients. Neither Cargo target downloads an SDK or adds Rust dependencies. Native utilities remain separately installed tools under their own licenses.

```sh
cargo build --offline --locked --features adapter-platform --bin foxforge-platform
platform=./target/debug/foxforge-platform
printf 'Running\nStopped\n' | "$platform" --stdin win-services --expect 2
printf 'ONLINE\nDEGRADED\n' | "$platform" --stdin freebsd-pools --expect 2
```

The first example counts one inactive service. The second exits 1 because one pool is degraded. Every report has `authorized: false`. Exit 0 requests manual review. Exit 2 holds unexpected counts, unknown states and incomplete observations. A known adverse observation takes precedence and exits 1. Invalid inputs, denied access, a nonzero client exit, diagnostics on stderr and timeouts exit 64 without exposing command output. A rejected query cannot establish the reason for failure.

## Select a query

Use `--live QUERY --expect ROWS` only on the intended machine with a trusted absolute PATH, private working directory, trusted native client configuration and existing read permission. Use an unprivileged account. The adapter neither prompts for credentials nor elevates privileges. It forwards HOME, USERPROFILE and SystemRoot if set, plus XDG_RUNTIME_DIR and WAYLAND_DISPLAY for Wayland. Clients can contact local daemons or maintain their own caches. Inspect the [fixed command list](../adapters/platform/native.rs) first. System tools and output formats vary by release.

Use an independent expected count from 1 to 100,000. An empty inventory cannot produce a positive decision. A timeout of 30 seconds applies to direct child execution, adjustable with `--timeout SECONDS` from 1 to 120. A timeout cannot guarantee termination of descendants. Captured UTF-8 text must end with a newline, with at most 8 MiB, 100,000 lines and 65,536 bytes per line. Replay only sanitized captures with `--stdin` using the same query and expected count. Replays lack process status and freshness. Keep raw output private. Counts alone cannot establish identity, completeness or provenance.

| Platform | Query | What one row means |
| --- | --- | --- |
| Windows | `win-services` | Local service status from Get-Service. Stopped and paused services count as inactive. Pending transitions hold. |
| Windows | `win-devices` | Present [PnP device](https://learn.microsoft.com/en-us/powershell/module/pnpdevice/get-pnpdevice). Errors and degradation block. Unknown status holds. |
| Windows | `win-build` | One Win32_OperatingSystem build number from CIM. |
| macOS | `mac-keychains` | A distinct path in the user's keychain search list. No items, passwords or keys are read. |
| macOS | `mac-signature` | One successful, silent, strict codesign verification of the system Calculator app. Live only. It never signs or checks other apps. |
| macOS | `mac-version` | One sw_vers product version. The report retains the major number. |
| Arch | `arch-packages` | One [pacman file check](https://man.archlinux.org/man/pacman.8) per package. Reported missing files block. Client errors reject the entire read. |
| Wayland | `wayland-outputs` | An advertised wl_output global from wayland-info. Missing wl_compositor holds. |
| Arch | `arch-snapshots` | A nonzero Snapper snapshot ID under the default configuration. |
| Arch | `arch-rollback` | A changed path in the [Snapper comparison](https://man.archlinux.org/man/snapper.8) against the running filesystem. Live only. Supply `--snapshot ID` in place of a timeout. No undo or boot target change occurs. |
| Debian, Ubuntu | `debian-packages` | A dpkg database status. Half-installed or half-configured packages block, incomplete transitions hold. |
| Debian, Ubuntu | `debian-repos` | A distinct package index in the [cached APT policy](https://manpages.debian.org/testing/apt/apt-cache.8.en.html). Non-HTTPS entries hold for transport review. This check cannot verify repository trust or index age. |
| Debian, Ubuntu | `debian-vms` | Running domain ID on the local libvirt system connection opened read-only. |
| RHEL, Fedora | `rhel-images` | One OSTree deployment. Missing boot selection holds. |
| RHEL, Fedora | `rhel-policy` | One SELinux runtime status. Permissive or disabled blocks. |
| FreeBSD | `freebsd-jails` | A distinct active jail ID. |
| FreeBSD | `freebsd-pf` | One PF status. Disabled filtering blocks. |
| FreeBSD | `freebsd-pools` | One ZFS pool health observation. Recognized unhealthy states block. |
| NixOS | `nix-eval` | One strict [evaluation](https://nix.dev/manual/nix/2.19/command-ref/nix-instantiate) of builtins.currentSystem. Supported Linux architectures are x86_64, i686, aarch64 and riscv64. |
| NixOS | `nix-store` | A distinct path in the current system closure from nix-store. |
| NixOS | `nix-caches` | A configured substituter from [nix config show](https://nix.dev/manual/nix/2.27/command-ref/new-cli/nix3-config-show). Non-HTTPS entries hold. Availability and cache signatures require separate checks. |
| MINIX 3 | `minix-runtime` | One successful runtime and child-process pipe round trip from the helper below. |

For example, an authorized Arch owner can measure the rollback scope with `"$platform" --live arch-rollback --expect 12 --snapshot 5`. A mismatch holds the check. Identifiers, service names, hostnames, paths and cache URLs are omitted from reports. `version` holds the Windows build, macOS or MINIX major version, or selected staging revision. Other queries use zero.

## Stage a script-free package and roll back its selection

Use a new private local directory under your control. Input is embedded as plaintext in the package after CRLF normalization. Supply only sanitized observations up to 65,536 bytes and never include credentials. The example writes two uncompressed [Debian packages](https://manpages.debian.org/testing/dpkg-dev/deb.5.en.html). Replace `debian-package` with `arch-package` to build Arch .pkg.tar archives with .PKGINFO metadata.

```sh
umask 077
stage=$(mktemp -d)
printf 'fixture one\n' | "$platform" --stage debian-package 1 "$stage"
printf 'fixture two\n' | "$platform" --stage debian-package 2 "$stage"
printf 'fixture one\n' | "$platform" --rollback debian-package 1 "$stage"
```

The package contains only a fixed documentation payload under `usr/share/doc/foxforge-evidence/` and packaging metadata. Revisions are positive integers up to 999,999. Staging creates a new archive without replacing any existing archive. Rollback requires a lower revision and reconstructs the entire archive from independently supplied input. Selection changes only when the bytes match exactly. The `.selected` file records the selected revision. A `.pending` file excludes competing writers before an atomic rename. On interrupted writes inspect the directory and use a new stage if integrity is uncertain. Keep the directory private throughout and securely dispose of all copies when done.

This workflow never installs a package, runs scripts, reverts the host, changes a VM, alters SELinux or PF, administers jails or rewrites a store. The active host controls remain with the platform owner. The artifacts carry no signature or repository approval.

## MINIX 3 target

On a MINIX 3 test host build the small native helper with the system C compiler. Its libc calls perform a process-manager identity check, exchange process IDs through two pipes and verify the child exit status. Only the final fixed marker leaves the helper. The Rust reader can remain on another machine.

```sh
cc -std=c99 -o foxforge-minix-probe adapters/platform/minix-probe.c
./foxforge-minix-probe
```

On a target without a compiler run `sh adapters/platform/minix-probe.sh` for the reduced shell request/reply pipe check. Both variants check the OS and release. Transfer the successful marker through a trusted channel to `"$platform" --stdin minix-runtime --expect 1`. The marker alone cannot distinguish the two probe implementations. Record which variant ran. There is no dependency on a MINIX Rust standard library.

## Verification boundary

[Isolated tests](../tests/platform-adapter.py) replace native utilities with local fixtures, check fixed arguments, compare Nix and macOS projections to the core importer and exercise real package bytes and rollback in a temporary directory. They run the shell IPC probe against synthetic uname responses and compile the C probe with synthetic uname when a C compiler is available. Native device behavior, installed client compatibility, privileges, signing trust and real target deployment remain independent validation work.
