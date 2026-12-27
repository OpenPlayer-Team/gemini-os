//! Update manifest format and verification helpers for GEMINI-OS.
//!
//! This crate defines the on-disk / on-wire manifest format used by the
//! update client and the verification primitives (hash checks) that do not
//! require a network stack. Signature verification is optional and is only
//! available when a verifier backend is supplied by the caller.

#![no_std]

use core::fmt;

/// Magic bytes identifying a GEMINI-OS update manifest.
pub const MANIFEST_MAGIC: &[u8] = b"GEMINI-UPDATE-MANIFEST\0";

/// Manifest format version.
pub const MANIFEST_VERSION: u32 = 1;

/// Maximum length of a component name.
pub const MAX_COMPONENT_NAME: usize = 32;
/// Maximum number of components in one manifest.
pub const MAX_COMPONENTS: usize = 16;
/// Length of a SHA-256 digest in bytes.
pub const SHA256_LEN: usize = 32;

/// One component entry inside a manifest.
#[derive(Clone, Copy)]
pub struct Component {
    /// Component name (ASCII, NUL-padded).
    pub name: [u8; MAX_COMPONENT_NAME],
    /// Name length in bytes.
    pub name_len: u8,
    /// Expected SHA-256 of the component payload.
    pub sha256: [u8; SHA256_LEN],
    /// Size of the component payload in bytes.
    pub size_bytes: u64,
    /// Component version string (ASCII, NUL-padded), max 16 bytes.
    pub version: [u8; 16],
    pub version_len: u8,
}

impl Component {
    pub const fn empty() -> Self {
        Self {
            name: [0; MAX_COMPONENT_NAME],
            name_len: 0,
            sha256: [0; SHA256_LEN],
            size_bytes: 0,
            version: [0; 16],
            version_len: 0,
        }
    }

    pub fn name_str(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len as usize]).unwrap_or("")
    }

    pub fn version_str(&self) -> &str {
        core::str::from_utf8(&self.version[..self.version_len as usize]).unwrap_or("")
    }
}

/// A parsed update manifest.
#[derive(Clone, Copy)]
pub struct Manifest {
    /// Manifest format version.
    pub version: u32,
    /// OS version this manifest describes.
    pub os_version: [u8; 16],
    pub os_version_len: u8,
    /// Architecture (e.g. "x86_64", "armv6").
    pub arch: [u8; 16],
    pub arch_len: u8,
    /// Git commit (short) this build was produced from.
    pub commit: [u8; 16],
    pub commit_len: u8,
    /// Build date (UTC, ISO-8601).
    pub build_date: [u8; 24],
    pub build_date_len: u8,
    /// Number of components.
    pub component_count: u8,
    /// Component entries.
    pub components: [Component; MAX_COMPONENTS],
    /// Whether the manifest carries a signature blob.
    pub has_signature: bool,
}

impl Manifest {
    pub const fn empty() -> Self {
        Self {
            version: MANIFEST_VERSION,
            os_version: [0; 16],
            os_version_len: 0,
            arch: [0; 16],
            arch_len: 0,
            commit: [0; 16],
            commit_len: 0,
            build_date: [0; 24],
            build_date_len: 0,
            component_count: 0,
            components: [Component::empty(); MAX_COMPONENTS],
            has_signature: false,
        }
    }

    pub fn os_version_str(&self) -> &str {
        core::str::from_utf8(&self.os_version[..self.os_version_len as usize]).unwrap_or("")
    }
    pub fn arch_str(&self) -> &str {
        core::str::from_utf8(&self.arch[..self.arch_len as usize]).unwrap_or("")
    }
    pub fn commit_str(&self) -> &str {
        core::str::from_utf8(&self.commit[..self.commit_len as usize]).unwrap_or("")
    }
    pub fn build_date_str(&self) -> &str {
        core::str::from_utf8(&self.build_date[..self.build_date_len as usize]).unwrap_or("")
    }
}

/// Errors returned by manifest parsing / verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateError {
    BadMagic,
    BadVersion,
    Truncated,
    TooManyComponents,
    InvalidField,
    HashMismatch,
    SignatureMissing,
    SignatureInvalid,
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            UpdateError::BadMagic => "bad manifest magic",
            UpdateError::BadVersion => "unsupported manifest version",
            UpdateError::Truncated => "truncated manifest",
            UpdateError::TooManyComponents => "too many components",
            UpdateError::InvalidField => "invalid field",
            UpdateError::HashMismatch => "hash mismatch",
            UpdateError::SignatureMissing => "signature missing",
            UpdateError::SignatureInvalid => "signature invalid",
        };
        f.write_str(text)
    }
}

/// Verify that a computed SHA-256 matches the expected value.
pub fn verify_sha256(
    expected: &[u8; SHA256_LEN],
    actual: &[u8; SHA256_LEN],
) -> Result<(), UpdateError> {
    // Constant-time comparison.
    let mut diff = 0u8;
    for i in 0..SHA256_LEN {
        diff |= expected[i] ^ actual[i];
    }
    if diff == 0 {
        Ok(())
    } else {
        Err(UpdateError::HashMismatch)
    }
}

/// A verifier backend for signatures. Implementations are platform-specific
/// (e.g. a host-side tool or a future in-kernel crypto module).
pub trait SignatureVerifier {
    fn verify(&self, manifest_bytes: &[u8], signature: &[u8]) -> bool;
}

/// Verify a manifest's signature if a verifier is available. Returns
/// `SignatureMissing` when the manifest has no signature, `SignatureInvalid`
/// when verification fails.
pub fn verify_signature<V: SignatureVerifier>(
    verifier: &V,
    manifest_bytes: &[u8],
    signature: &[u8],
) -> Result<(), UpdateError> {
    if signature.is_empty() {
        return Err(UpdateError::SignatureMissing);
    }
    if verifier.verify(manifest_bytes, signature) {
        Ok(())
    } else {
        Err(UpdateError::SignatureInvalid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_match() {
        let a = [1u8; SHA256_LEN];
        let b = [1u8; SHA256_LEN];
        assert!(verify_sha256(&a, &b).is_ok());
    }

    #[test]
    fn sha256_mismatch() {
        let a = [1u8; SHA256_LEN];
        let mut b = [1u8; SHA256_LEN];
        b[0] = 2;
        assert_eq!(verify_sha256(&a, &b), Err(UpdateError::HashMismatch));
    }

    #[test]
    fn constant_time_not_short_circuit() {
        // Just ensure the function runs for full length.
        let a = [0u8; SHA256_LEN];
        let b = [0u8; SHA256_LEN];
        assert!(verify_sha256(&a, &b).is_ok());
    }

    struct AlwaysOk;
    impl SignatureVerifier for AlwaysOk {
        fn verify(&self, _m: &[u8], _s: &[u8]) -> bool {
            true
        }
    }

    #[test]
    fn signature_ok() {
        let v = AlwaysOk;
        assert!(verify_signature(&v, b"data", b"sig").is_ok());
    }

    #[test]
    fn signature_missing() {
        let v = AlwaysOk;
        assert_eq!(
            verify_signature(&v, b"data", &[]),
            Err(UpdateError::SignatureMissing)
        );
    }
}
