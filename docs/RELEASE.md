# Release engineering

## Versioning

Each build reports version, architecture, commit, build date, mode and included
components. The commit is captured at compile time (kernel/build.rs). Dirty
working trees are marked with `-dirty`.

## Build

Reproducible build:

- `make iso` (or `./scripts/build-iso.sh`)
- Set `SOURCE_DATE_EPOCH` for reproducible timestamps.

## Artifacts

- `build/gemini-os-<version>-x86_64.iso`
- `build/gemini-os-<version>-x86_64.iso.sha256`
- `build/gemini-os-<version>-x86_64.manifest.txt`
- `build/gemini-disk-<version>.img` and its checksum

## Integrity

Checksums are verified by `make verify`.

## CI

See `.github/workflows/ci.yml`. Jobs: fmt, clippy (host + kernel), host tests,
ISO build, QEMU BIOS/UEFI boot tests, artifact upload.