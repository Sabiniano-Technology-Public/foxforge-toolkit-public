# Review a saved inventory

Use a short, redacted export to check coverage before a handoff. This importer reads standard input once and prints an aggregate JSON report. It needs no account, device connection, special privileges or native SDK. FoxForge never runs the export tools.

## Try the fictional examples

Build the CLI from the repository root and run these commands in a POSIX shell.

```sh
cargo build --offline --locked
cli=./target/debug/foxforge
"$cli" inventory aws --expect 3 < examples/inventory/aws.txt
"$cli" inventory entra --expect 3 < examples/inventory/entra.csv
"$cli" inventory linux < examples/inventory/linux.txt
"$cli" inventory windows --expect 3 < examples/inventory/windows.csv
```

The EC2 example reports two running instances out of three rows. The last command intentionally exits 2. Only two Windows rows arrived for three expected devices. Ask the owner for the missing evidence before reviewing the rollout.

## Check coverage and age

```sh
"$cli" inventory aws --expect 3 --expect-active 2 --window 1770000000 1770000600 900 < examples/inventory/aws.txt
```

* `--expect ROWS` checks an exact positive count of records, excluding CSV headers. A release or memory snapshot describes one endpoint. Without this flag the report leaves `expected_rows` null.
* `--expect-active N` checks an exact number of running VMs for AWS and Azure or enabled accounts for AD and Entra. Use a value from 0 to 65,536. If supplied, `--expect` must be at least this count. A mismatch or any unknown state holds the report even when the total row count matches. A matching count cannot establish which particular machines or accounts were active.
* `--window CAPTURED AS_OF MAX_AGE` uses positive integer Unix seconds for both timestamps and seconds for the limit. In this example the evidence was 600 seconds old against a 900-second limit. Equality is accepted. Supply times from a trusted capture log. FoxForge cannot verify timestamps, signatures, identity or coverage independently. Without this flag freshness is `unchecked`.
* Exit 0 requests manual review. Exit 2 holds a mismatched count, stale or future capture, unknown state or partial Debian installation. Exit 64 rejects malformed or unsupported input without printing it.
* A stopped VM or disabled account can be intentional. These facts are counted separately. No inventory proves a successful sign-in, patch compliance or readiness to proceed. The report always sets `authorized` to false.

## Compare software snapshots

Use `--compare` with `dpkg`, `pacman`, `rpm`, `pkg`, `nix`, `hotfix` or `pkgutil`. Put the baseline first and the current data second, separated by a line containing just `---`. Use the same projection, endpoint and scope for each snapshot. Both must be nonempty and fit together within the input limit.

```sh
"$cli" inventory dpkg --compare --expect 2 < examples/inventory/packages.tsv
```

The example exits 2. One row was retained and the codec version changed. That replacement counts as one removal and one addition. The comparison matches exact rows, ignoring order and line endings. It makes no assumptions about version precedence. A change or partial installation on either side holds the report. The JSON includes only counts and flags. Check the original records locally to identify a package. For a planned change, compare the current snapshot against the intended end state.

`rows`, `--expect`, `--window` and ordinary package counts apply to the current snapshot. `baseline_incomplete` flags partial baseline installs and `incomplete` covers both snapshots. Verify baseline provenance and age separately.

## Prepare a projection

Keep only the fields listed here. Prefer data that has already been reduced by the system owner. Strip unrelated columns before handing an export to FoxForge. Never submit account names, addresses, machine names, cloud IDs, credentials or full directory dumps. Keep inputs and reports outside Git. Anonymized rows cannot establish uniqueness, so verify the scope and remove duplicate assets at the source.

| Format | Accepted input | Summary |
| --- | --- | --- |
| `aws` | [EC2](https://docs.aws.amazon.com/cli/latest/reference/ec2/describe-instances.html) text projection `Reservations[].Instances[].[State.Name]`, one state per line | Running, other and unknown (`None`) |
| `azure` | [Azure VM](https://learn.microsoft.com/en-us/cli/azure/use-azure-cli-successfully-tips) powerState column as TSV, e.g. `VM running`, `VM stopped`, `VM deallocated` | Running, other and unknown (`VM unknown`) |
| `ad`, `entra` | One CSV column with header `Enabled` or `AccountEnabled` respectively. Use true, false, `null` or a quoted empty cell. Case is ignored for the header and booleans. | Enabled, disabled and unknown |
| `windows` | [Win32_OperatingSystem](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-operatingsystem) CSV with header `Version,BuildNumber,OSArchitecture`. The third version component must equal the build number. Accepts `64-bit` or `32-bit`. | Distinct builds and 64-bit OS count |
| `macos` | Saved `sw_vers -productVersion` output, e.g. `15.2.1` | Major and minor version |
| `linux`, `nixos` | [os-release](https://www.freedesktop.org/software/systemd/man/latest/os-release.html) lines `ID` and numeric `VERSION_ID` only. Supports arch, debian, ubuntu, fedora, rhel, centos, rocky, almalinux and nixos. Arch can omit the version. The nixos format requires ID nixos. | Family and major version |
| `meminfo` | Only `MemTotal:` and `MemAvailable:` lines from a [procfs](https://man7.org/linux/man-pages/man5/proc_meminfo.5.html) snapshot in kB | Estimated percentage available, rounded down |
| `pacman` | Saved `pacman -Q` rows, package and version separated by one space | Distinct names and installed count |
| `dpkg` | [dpkg-query](https://manpages.debian.org/bookworm/dpkg/dpkg-query.1.en.html) TSV with binary:Package, Version and db:Status-Status. Only `not-installed` may omit the version value. | Distinct names, installed and partial counts |
| `rpm` | RPM query TSV with NAME, VERSION-RELEASE and ARCH | Distinct names and installed count |
| `pkg` | FreeBSD [pkg query](https://man.freebsd.org/cgi/man.cgi?query=pkg-query&sektion=8) TSV with name and version. Versions may include a numeric epoch after a comma. | Distinct names and installed count |
| `hotfix` | Windows [HotFixID](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-quickfixengineering) values only, one per line without a header. Use uppercase KB followed by 4–10 digits without a leading zero. | Count of supplied KB records. This source covers only a subset of Windows updates. |
| `pkgutil` | macOS [pkgutil --pkgs](https://man.freebsd.org/cgi/man.cgi?manpath=macOS+26.7&query=pkgutil&sektion=1) receipt IDs, one per line, up to 256 characters in two or more dot-separated groups of ASCII letters, digits, underscores or hyphens. | Receipt count. A receipt alone cannot establish that files are still installed. |
| `freebsd`, `minix` | A single `uname -sr` line, e.g. `FreeBSD 14.2-RELEASE-p2` or `Minix 3.3.0` | Major and minor version |
| `nix` | A saved Nix closure listing with one `/nix/store/<32-character Nix base32 hash>-<name>` per line | Unique store path count |

Use 1–65,536 bytes of printable ASCII with tabs, LF or CRLF and an optional leading UTF-8 BOM. Lines may contain up to 1,024 bytes. Blank lines, extra columns, malformed quoting and unsupported values fail the import. CSV cells may be enclosed in double quotes. Embedded quotes, commas and line breaks are unsupported. Package fields allow up to 256 ASCII letters, digits or characters from `+-_.:~@^`. Exact duplicate package rows and duplicate store paths are rejected. Only RPM permits multiple versions or architectures for one name. Select a bounded batch before exporting large inventories and reconcile each batch independently.

These adapters process saved observations only. They do not install software, manage users, mount a Nix store, read live process files or supply a MINIX executable.
