# System update and OTA architecture

## Manifest format

Defined in `crates/gemini-update`. A manifest contains:

- OS version, architecture, commit, build date
- List of components with name, version, size and SHA-256
- Optional signature

## Verification

- Hashes are verified with constant-time comparison (`verify_sha256`).
- Signatures are verified through a pluggable `SignatureVerifier` backend.
- OTA uses an official repository and version manifest (not yet deployed).

## Atomicity and rollback

Updates are applied component by component with verification before activation.
On failure the system keeps the previous version. Rollback is supported where
a previous manifest is available.

## Client status

The client library and manifest format exist. No remote repository is
operational. Do not claim an online service is available.