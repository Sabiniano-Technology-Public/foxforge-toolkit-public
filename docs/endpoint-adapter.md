# Optional Linux endpoint collector

Build the separate Rust binary when you need an aggregate from one Linux endpoint or a saved capture. The standard FoxForge binary remains independent of this feature.

```sh
cargo build --offline --locked --features adapter-endpoint --bin foxforge-endpoint
endpoint=./target/debug/foxforge-endpoint
printf 'ID=arch\nBUILD_ID=rolling\n' | "$endpoint" --stdin linux
printf 'MemTotal: 1024 kB\nMemAvailable: 255 kB\n' | "$endpoint" --stdin meminfo
printf 'Package: demo\nArchitecture: amd64\nStatus: install ok installed\n' | "$endpoint" --stdin dpkg
printf '2\n' | "$endpoint" --stdin tpm
```

These examples report Arch with no major version, 24 percent memory available, one installed package and TPM major version 2. No option is selected by default. Use `--stdin` for a UTF-8 capture with LF or CRLF line endings. Use `--local` only when you want to read the machine running the binary. It accepts no arbitrary paths, starts no other programs and needs no network connection.

## Local use

Run the relevant command as an ordinary user. Each invocation reads only the selected source. Do not use elevated privileges if the source is unavailable.

```sh
"$endpoint" --local linux
"$endpoint" --local meminfo
"$endpoint" --local dpkg
"$endpoint" --local tpm
```

| Source | File and input limit | Report |
| --- | --- | --- |
| `linux` | [os-release](https://www.freedesktop.org/software/systemd/man/latest/os-release.html), 64 KiB. Uses `/etc/os-release`, falling back to `/usr/lib/os-release` only if missing. | Allowlisted family and numeric major version. Arch may omit the version. The parser reads assignments as data and never evaluates shell syntax. |
| `meminfo` | [`/proc/meminfo`](https://man7.org/linux/man-pages/man5/proc_meminfo.5.html), 64 KiB | Estimated available percentage, rounded down, using `MemAvailable` and `MemTotal` in kB. A container may see host memory here. This figure does not establish a container's allowance. |
| `dpkg` | [`/var/lib/dpkg/status`](https://manpages.debian.org/trixie/dpkg/dpkg.1.en.html), 16 MiB, at most 65,536 unique package and architecture pairs | Counts of records, installed packages, partial states, reinstall flags and packages selected to stay on hold. Names, versions, architecture labels and descriptions are omitted. |
| `tpm` | [Linux TPM sysfs attribute](https://github.com/torvalds/linux/blob/master/Documentation/ABI/stable/sysfs-class-tpm) at `/sys/class/tpm/tpm0/tpm_version_major`, 3 bytes | TCG specification major version for `tpm0` only. Accepts `1` or `2` with an optional line ending. |

TPM inventory reads one version attribute. It never opens a TPM device, accesses keys or requests attestation. This number cannot establish hardware type, key custody or attestation status. Missing files, denied access and unsupported versions exit 64 without a report. An unavailable attribute does not establish that the system lacks a TPM.

A Debian record must include one `Package`, `Architecture` and three-part `Status` field. The same package on two architectures counts twice. Unpacked, partially installed, partially configured and pending trigger states count as partial. Reinstall flags and selection holds can overlap with installed counts. Collect outside a package operation, since the adapter reads a single status snapshot without acquiring a lock.

JSON reports use `foxforge.endpoint.v1` and always set `authorized` to false. Exit 0 requests human review. Exit 2 puts partial installations or reinstall flags on hold. A deliberate package selection hold alone does not indicate a broken installation. Exit 64 rejects malformed, unsupported, oversized or unavailable evidence. Empty inputs, NULs and lines exceeding 64 KiB are rejected. No output establishes patch compliance or grants permission to make a change.

## Send a limited projection to FoxForge

For the two compatible [inventory formats](inventory.md), `--projection` emits the selected fields only. This exposes the numeric release or exact memory readings to the receiving process. Omit the flag for aggregate JSON. The package adapter never exports package identities.

```sh
cargo build --offline --locked --bin foxforge
"$endpoint" --local linux --projection | ./target/debug/foxforge inventory linux
"$endpoint" --local meminfo --projection | ./target/debug/foxforge inventory meminfo
```

The integration tests use fictional standard input and compare the projections against core reports. With both binaries built, run `python3 -IB tests/endpoint-adapter.py "$endpoint" ./target/debug/foxforge`.
