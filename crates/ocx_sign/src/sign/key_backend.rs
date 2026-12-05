// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! [`KeyBackend`] — the narrow signing primitive behind key-mode signing.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use sha2::{Digest as _, Sha256};

use ocx_trust::key_ref::{KeyBackendKind, KeyEnvError, MAX_KEY_PEM_BYTES, Scheme, read_key_env};
use ocx_util::fs::{BoundedReadError, read_bounded};

/// Turn a digest into a signature without ever exposing private key material.
///
/// KMS-shaped (`async`, no `private_key()` accessor), or the first remote backend cannot implement it.
#[async_trait::async_trait]
pub trait KeyBackend: Send + Sync {
    /// Sign an already-hashed message: `digest` is raw hash bytes; returns a DER signature.
    ///
    /// # Errors
    ///
    /// [`KeyBackendError::Io`] when the key cannot be read, [`KeyBackendError::MalformedKey`] when it is rejected.
    async fn sign_prehash(&self, digest: &[u8]) -> Result<Vec<u8>, KeyBackendError>;

    /// The DER `SubjectPublicKeyInfo` of this backend's public key.
    fn public_key_der(&self) -> &[u8];

    fn kind(&self) -> KeyBackendKind;

    /// The bundle's `verificationMaterial.publicKey.hint`; never override, the derivation is wire-fixed.
    fn hint(&self) -> String {
        public_key_hint(self.public_key_der())
    }
}

/// The cosign-compatible key hint: standard base64 (padded) of SHA-256 of the DER SPKI.
///
/// A wire format cosign matches on: URL-safe or unpadded base64 yields a hint no verifier recognises.
pub fn public_key_hint(spki_der: &[u8]) -> String {
    BASE64.encode(Sha256::digest(spki_der))
}

/// The [`public_key_hint`] of an SPKI PEM, or `None` when the text is not one.
///
/// Names a key the same way on every signature artifact, which a referrer digest does not.
pub fn public_key_hint_from_pem(pem_text: &[u8]) -> Option<String> {
    let block = pem::parse(pem_text).ok()?;
    (block.tag() == "PUBLIC KEY").then(|| public_key_hint(block.contents()))
}

/// Why a [`KeyBackend`] could not sign.
#[derive(Debug, thiserror::Error)]
pub enum KeyBackendError {
    /// Transient backend failure (exit 75); reserved for the first remote backend, nothing constructs it yet.
    #[error("key backend unavailable: {reason}")]
    Unavailable { reason: String },
    /// The key material could not be read from its location (exit 74).
    #[error("cannot read key material")]
    Io(#[source] std::io::Error),
    /// The key material is present but not a key this backend accepts (exit 65).
    #[error("malformed key material: {reason}")]
    MalformedKey {
        /// What about the material was rejected.
        reason: String,
    },
    /// A recognised backend with no implementation (exit 82).
    #[error("unsupported key backend `{scheme}`")]
    Unsupported {
        /// The backend named by the key reference.
        scheme: Scheme,
    },
    /// `OCX_KEY_PASSWORD` is a reference that cannot be resolved; classified as the reference error is.
    #[error(transparent)]
    Reference(#[from] ocx_env::ReferenceError),
}

/// The environment variable holding the password for an encrypted private key, as the registry declares it.
pub const OCX_KEY_PASSWORD: &str = ocx_env::OCX_KEY_PASSWORD.declaration().name;

/// The password guarding an encrypted private key, from [`OCX_KEY_PASSWORD`].
///
/// Unset reads as the empty password, a legal cosign key. Never a flag: `argv` is host-visible.
///
/// # Errors
///
/// [`ocx_env::ReferenceError`] when the variable is a reference that cannot be resolved: never read as the empty password.
pub fn key_password() -> Result<String, ocx_env::ReferenceError> {
    Ok(ocx_env::OCX_KEY_PASSWORD
        .get()?
        .map(ocx_env::Sensitive::into_inner)
        .unwrap_or_default())
}

/// A key pair decrypted by `sigstore` from a cosign `ENCRYPTED SIGSTORE PRIVATE KEY` PEM (P-256).
pub struct PemKeyBackend {
    signing_key: p256::ecdsa::SigningKey,
    public_key_der: Vec<u8>,
    /// Published as `signatures[].key_backend`, so only a constructor that knows the source sets it.
    kind: KeyBackendKind,
}

/// By hand: a derived `Debug` would print the private scalar.
impl std::fmt::Debug for PemKeyBackend {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PemKeyBackend")
            .field("kind", &self.kind)
            .field("hint", &self.hint())
            .finish_non_exhaustive()
    }
}

impl PemKeyBackend {
    /// Read and decrypt the private key at `path`, taking the password from `OCX_KEY_PASSWORD`.
    ///
    /// # Errors
    ///
    /// [`KeyBackendError::Io`] when the file cannot be read, and whatever [`from_encrypted_pem`](Self::from_encrypted_pem) raises.
    pub fn open(path: &std::path::Path) -> Result<Self, KeyBackendError> {
        let pem = read_key_pem(path)?;
        Self::from_encrypted_pem(&pem, key_password()?.as_bytes(), KeyBackendKind::File)
    }

    /// Decrypt the PEM held **in** the environment variable `name` (`--key env://NAME`), never a path.
    ///
    /// # Errors
    ///
    /// [`KeyBackendError::Io`] when unset or empty, [`KeyBackendError::MalformedKey`] over [`MAX_KEY_PEM_BYTES`],
    /// and whatever [`from_encrypted_pem`](Self::from_encrypted_pem) raises.
    pub fn open_env(name: &str) -> Result<Self, KeyBackendError> {
        let pem = read_key_env(name).map_err(|error| match error {
            // Same class and exit code as a missing key file.
            KeyEnvError::Unset { .. } => {
                KeyBackendError::Io(std::io::Error::new(std::io::ErrorKind::NotFound, error.to_string()))
            }
            KeyEnvError::TooLarge { .. } => KeyBackendError::MalformedKey {
                reason: error.to_string(),
            },
        })?;
        Self::from_encrypted_pem(pem.as_bytes(), key_password()?.as_bytes(), KeyBackendKind::Env)
    }
}

/// Read a private-key PEM, bounded, refusing anything but a regular file.
///
/// Never a bare `std::fs::read`: `--key /dev/zero` reads until memory runs out (CWE-400).
fn read_key_pem(path: &std::path::Path) -> Result<Vec<u8>, KeyBackendError> {
    read_bounded(path, MAX_KEY_PEM_BYTES).map_err(|error| match error {
        BoundedReadError::TooLarge { cap, .. } => KeyBackendError::MalformedKey {
            reason: format!("larger than {cap} bytes, which no private key is"),
        },
        // Carried raw: its `ErrorKind` separates a missing key from an unreadable one downstream.
        BoundedReadError::Io { source, .. } => KeyBackendError::Io(source),
        not_regular => KeyBackendError::Io(std::io::Error::other(not_regular.to_string())),
    })
}

impl PemKeyBackend {
    /// Decrypt a cosign `ENCRYPTED SIGSTORE PRIVATE KEY` PEM; an empty `password` is legal.
    ///
    /// # Errors
    ///
    /// [`KeyBackendError::MalformedKey`] when it does not decrypt, or is not ECDSA P-256.
    pub fn from_encrypted_pem(pem: &[u8], password: &[u8], kind: KeyBackendKind) -> Result<Self, KeyBackendError> {
        let pair =
            sigstore::crypto::signing_key::SigStoreKeyPair::from_encrypted_pem(pem, password).map_err(|error| {
                // Logged, not flattened: sigstore's Display names neither actionable cause.
                log::debug!("encrypted key PEM rejected by sigstore: {error}");
                KeyBackendError::MalformedKey {
                    reason: "not a cosign ENCRYPTED SIGSTORE PRIVATE KEY, or the password in OCX_KEY_PASSWORD is \
                             wrong"
                        .to_owned(),
                }
            })?;

        // P-256 only: refuse another curve by name, or it fails later with a signature no verifier accepts.
        let private_key_der = pair.private_key_to_der().map_err(|error| {
            log::debug!("decrypted key could not be re-encoded as PKCS#8 DER: {error}");
            KeyBackendError::MalformedKey {
                reason: "the decrypted key could not be read as PKCS#8".to_owned(),
            }
        })?;
        let signing_key =
            <p256::ecdsa::SigningKey as p256::pkcs8::DecodePrivateKey>::from_pkcs8_der(private_key_der.as_ref())
                .map_err(|error| {
                    log::debug!("decrypted key is not ECDSA P-256: {error}");
                    KeyBackendError::MalformedKey {
                        reason: "not an ECDSA P-256 key; OCX signs with P-256, as cosign generates by default"
                            .to_owned(),
                    }
                })?;

        let public_key_der = pair.public_key_to_der().map_err(|error| {
            log::debug!("public half could not be encoded as SPKI DER: {error}");
            KeyBackendError::MalformedKey {
                reason: "the key's public half could not be encoded as SPKI".to_owned(),
            }
        })?;

        Ok(Self {
            signing_key,
            public_key_der,
            kind,
        })
    }
}

#[async_trait::async_trait]
impl KeyBackend for PemKeyBackend {
    async fn sign_prehash(&self, digest: &[u8]) -> Result<Vec<u8>, KeyBackendError> {
        sign_prehash_p256(&self.signing_key, digest)
    }

    fn public_key_der(&self) -> &[u8] {
        &self.public_key_der
    }

    fn kind(&self) -> KeyBackendKind {
        self.kind
    }
}

/// ECDSA P-256 over an already-hashed message, DER-encoded.
///
/// Shared with the test double, or the double stops standing in for the file backend.
fn sign_prehash_p256(signing_key: &p256::ecdsa::SigningKey, digest: &[u8]) -> Result<Vec<u8>, KeyBackendError> {
    use p256::ecdsa::signature::hazmat::PrehashSigner as _;

    let signature: p256::ecdsa::Signature = signing_key.sign_prehash(digest).map_err(|error| {
        log::debug!("ECDSA P-256 refused a {}-byte prehash: {error}", digest.len());
        KeyBackendError::MalformedKey {
            reason: format!(
                "cannot sign a {}-byte prehash with ECDSA P-256; expected a 32-byte SHA-256 digest",
                digest.len()
            ),
        }
    })?;
    Ok(signature.to_der().as_bytes().to_vec())
}

/// A deterministic in-memory [`KeyBackend`] over a fixed key.
///
/// The trait's second implementation: a trait is justified by a KMS-shaped
/// contract plus **an exercised double**, and this is the double. It exists so
/// the signing tests never read a key file, never touch `OCX_KEY_PASSWORD` and
/// never depend on a fixture's decryption succeeding — a signing bug and a
/// key-loading bug then fail different tests.
///
/// Deterministic by construction: the key is fixed, and p256's ECDSA is
/// RFC 6979, so one digest always yields one signature byte-for-byte.
#[cfg(test)]
pub struct StubKeyBackend {
    signing_key: p256::ecdsa::SigningKey,
    public_key_der: Vec<u8>,
}

#[cfg(test)]
impl StubKeyBackend {
    /// The double over a fixed non-zero scalar — the same idiom
    /// `signer.rs`'s tests use.
    #[must_use]
    pub fn fixed() -> Self {
        use p256::pkcs8::EncodePublicKey as _;

        let signing_key = p256::ecdsa::SigningKey::from_bytes(&[7u8; 32].into())
            .expect("a fixed non-zero scalar is a valid P-256 key");
        let public_key_der = signing_key
            .verifying_key()
            .to_public_key_der()
            .expect("a P-256 verifying key always encodes as SPKI")
            .as_bytes()
            .to_vec();
        Self {
            signing_key,
            public_key_der,
        }
    }
}

#[cfg(test)]
#[async_trait::async_trait]
impl KeyBackend for StubKeyBackend {
    async fn sign_prehash(&self, digest: &[u8]) -> Result<Vec<u8>, KeyBackendError> {
        sign_prehash_p256(&self.signing_key, digest)
    }

    fn public_key_der(&self) -> &[u8] {
        &self.public_key_der
    }

    fn kind(&self) -> KeyBackendKind {
        KeyBackendKind::File
    }
}

#[cfg(test)]
mod tests {
    use p256::pkcs8::{DecodePublicKey as _, EncodePublicKey as _};

    use super::*;
    use crate::sign::signer::sha256;

    /// Unset and empty both read as the empty password, and a set value is taken verbatim.
    #[test]
    fn the_key_password_is_the_variable_verbatim_or_empty() {
        let env = ocx_env::overrides::lock();
        env.remove(ocx_env::OCX_KEY_PASSWORD.declaration());
        assert_eq!(key_password().expect("a literal never fails"), "");
        env.set(ocx_env::OCX_KEY_PASSWORD.declaration(), "");
        assert_eq!(key_password().expect("a literal never fails"), "");
        env.set(ocx_env::OCX_KEY_PASSWORD.declaration(), " hunter2 ");
        assert_eq!(key_password().expect("a literal never fails"), " hunter2 ");
    }

    /// An unresolvable reference is an error, never the empty password.
    #[test]
    fn an_unresolvable_key_password_reference_is_an_error_not_the_empty_password() {
        let env = ocx_env::overrides::lock();
        let dir = tempfile::tempdir().expect("tempdir");
        env.set(
            ocx_env::OCX_KEY_PASSWORD.declaration(),
            format!("file://{}", dir.path().join("absent").display()),
        );
        let error = key_password().expect_err("an unreadable reference must not become an empty password");
        assert!(error.to_string().contains("OCX_KEY_PASSWORD"), "{error}");
    }

    /// A readable reference yields the file content, trailing line ending stripped.
    #[test]
    fn a_key_password_file_reference_yields_the_file_content() {
        let env = ocx_env::overrides::lock();
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("pw");
        std::fs::write(&path, "hunter2\n").expect("write");
        env.set(
            ocx_env::OCX_KEY_PASSWORD.declaration(),
            format!("file://{}", path.display()),
        );
        assert_eq!(key_password().expect("readable"), "hunter2");
    }

    /// The key the key-mode golden fixtures were signed with. `include_str!`
    /// rather than a runtime read on purpose: a moved fixture becomes a
    /// compile error, which is the failure mode we want.
    const GOLDEN_PUBLIC_KEY_PEM: &str = include_str!("../../../../test/tests/fixtures/golden/keys/cosign.pub");

    /// The cosign-produced key-mode bundle. Its `publicKey.hint` is the
    /// measured wire value this derivation must reproduce.
    const GOLDEN_KEY_BUNDLE: &str = include_str!("../../../../test/tests/fixtures/golden/key_bundle.json");

    /// T-06. Pinned twice: against the hint cosign actually wrote into the
    /// golden bundle, and against the literal — so regenerating the key pair
    /// cannot move both sides together and leave the test green.
    #[test]
    fn public_key_hint_matches_cosign() {
        let key = p256::PublicKey::from_public_key_pem(GOLDEN_PUBLIC_KEY_PEM).expect("golden key is a P-256 SPKI PEM");
        let der = key.to_public_key_der().expect("re-encode SPKI");

        let bundle: serde_json::Value = serde_json::from_str(GOLDEN_KEY_BUNDLE).expect("golden bundle is JSON");
        let published = bundle
            .pointer("/verificationMaterial/publicKey/hint")
            .and_then(serde_json::Value::as_str)
            .expect("golden bundle carries a publicKey hint");

        assert_eq!(public_key_hint(der.as_bytes()), published);
        assert_eq!(published, "IPToq8s+AghvzWpOChKmKD7Pi00bHB6zR/NABNmDFtA=");
    }

    #[test]
    fn public_key_hint_from_pem_names_a_public_key_and_nothing_else() {
        assert_eq!(
            public_key_hint_from_pem(GOLDEN_PUBLIC_KEY_PEM.as_bytes()).as_deref(),
            Some("IPToq8s+AghvzWpOChKmKD7Pi00bHB6zR/NABNmDFtA=")
        );
        assert_eq!(public_key_hint_from_pem(b"not a pem"), None);
        let private = "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n";
        assert_eq!(public_key_hint_from_pem(private.as_bytes()), None);
    }

    /// The private half of the golden pair, as `cosign generate-key-pair` wrote
    /// it: `ENCRYPTED SIGSTORE PRIVATE KEY`, scrypt-wrapped.
    const GOLDEN_PRIVATE_KEY_PEM: &str = include_str!("../../../../test/tests/fixtures/golden/keys/cosign.key");

    /// Written down in `test/tests/fixtures/golden/keys/README.md` and in
    /// `generate.py`, because it guards a key that signs nothing outside this
    /// repository's own fixtures.
    const GOLDEN_KEY_PASSWORD: &[u8] = b"ocxtest";

    /// The message the round-trip tests sign. Verification hashes it itself
    /// (ring's `ECDSA_P256_SHA256_ASN1` takes the message, not the digest), so
    /// signing `sha256(MESSAGE)` through `sign_prehash` and verifying against
    /// `MESSAGE` is what proves the prehash pipeline produces the same bytes an
    /// ordinary verifier expects — the exact shape cosign uses.
    const MESSAGE: &[u8] = b"ocx key-mode round trip";

    fn verify_with_golden_public_key(signature_der: &[u8]) -> Result<(), sigstore::errors::SigstoreError> {
        sigstore::crypto::CosignVerificationKey::try_from_pem(GOLDEN_PUBLIC_KEY_PEM.as_bytes())
            .expect("cosign.pub is an SPKI PEM")
            .verify_signature(sigstore::crypto::Signature::Raw(signature_der), MESSAGE)
    }

    /// The whole point of WP9a's sign half: a key pair **cosign generated**
    /// round-trips through OCX. OCX signs with the encrypted private key, and
    /// the committed public key verifies the result.
    #[tokio::test]
    async fn a_cosign_generated_key_pair_signs_and_verifies() {
        let backend = PemKeyBackend::from_encrypted_pem(
            GOLDEN_PRIVATE_KEY_PEM.as_bytes(),
            GOLDEN_KEY_PASSWORD,
            KeyBackendKind::File,
        )
        .expect("the golden key decrypts under its documented password");

        let signature = backend
            .sign_prehash(&sha256(MESSAGE))
            .await
            .expect("signing a SHA-256 digest");

        verify_with_golden_public_key(&signature).expect("the golden public key verifies OCX's signature");
    }

    /// The backend must supply its own public key, and it must be the *same*
    /// key — otherwise the bundle would advertise a hint no verifier can match.
    #[test]
    fn the_backend_supplies_the_golden_public_key_and_its_cosign_hint() {
        let backend = PemKeyBackend::from_encrypted_pem(
            GOLDEN_PRIVATE_KEY_PEM.as_bytes(),
            GOLDEN_KEY_PASSWORD,
            KeyBackendKind::File,
        )
        .expect("the golden key decrypts");

        let expected = p256::PublicKey::from_public_key_pem(GOLDEN_PUBLIC_KEY_PEM)
            .expect("cosign.pub is a P-256 SPKI PEM")
            .to_public_key_der()
            .expect("re-encode SPKI");

        assert_eq!(backend.public_key_der(), expected.as_bytes());
        assert_eq!(backend.hint(), "IPToq8s+AghvzWpOChKmKD7Pi00bHB6zR/NABNmDFtA=");
        assert_eq!(backend.kind(), ocx_trust::key_ref::KeyBackendKind::File);
    }

    /// **An empty password is legal**, as cosign permits — a user who pressed
    /// enter twice at `generate-key-pair` gets a key with an empty passphrase,
    /// and that key must sign. Built by re-wrapping the golden key rather than
    /// committing a second fixture, so it exercises the identical envelope.
    #[tokio::test]
    async fn an_empty_password_opens_a_key_wrapped_with_one() {
        let pair = sigstore::crypto::signing_key::SigStoreKeyPair::from_encrypted_pem(
            GOLDEN_PRIVATE_KEY_PEM.as_bytes(),
            GOLDEN_KEY_PASSWORD,
        )
        .expect("the golden key decrypts");
        let wrapped_with_empty_password = pair
            .private_key_to_encrypted_pem(b"")
            .expect("re-wrap the same key under an empty password");

        let backend =
            PemKeyBackend::from_encrypted_pem(wrapped_with_empty_password.as_bytes(), b"", KeyBackendKind::File)
                .expect("an empty password opens a key wrapped with one");

        let signature = backend.sign_prehash(&sha256(MESSAGE)).await.expect("signing");
        verify_with_golden_public_key(&signature).expect("still the same key, so the golden public key verifies");
    }

    /// The wrong password must be refused, and the refusal must name what the
    /// operator can act on. Without this the empty-password test above proves
    /// only that *something* succeeded.
    #[test]
    fn a_wrong_password_is_refused_by_name() {
        let error = PemKeyBackend::from_encrypted_pem(
            GOLDEN_PRIVATE_KEY_PEM.as_bytes(),
            b"not-the-password",
            KeyBackendKind::File,
        )
        .expect_err("a wrong password cannot open the envelope");

        let KeyBackendError::MalformedKey { reason } = &error else {
            panic!("a wrong password is a malformed-material refusal, got {error:?}");
        };
        assert!(
            reason.contains("OCX_KEY_PASSWORD"),
            "the refusal must name the variable to fix: {reason}"
        );
    }

    /// An SPKI *public* key is not a private key, and saying so is the whole
    /// difference between an actionable error and "no such file or directory".
    #[test]
    fn a_public_key_is_not_accepted_as_a_signing_key() {
        let error = PemKeyBackend::from_encrypted_pem(
            GOLDEN_PUBLIC_KEY_PEM.as_bytes(),
            GOLDEN_KEY_PASSWORD,
            KeyBackendKind::File,
        )
        .expect_err("a public key cannot sign");
        assert!(matches!(error, KeyBackendError::MalformedKey { .. }), "got {error:?}");
    }

    /// A path that is not a regular file is an I/O refusal (74), not material
    /// the parser gets to judge (65).
    ///
    /// `/dev/null` is the discriminating case and the reason `is_file` is not
    /// redundant with the read: a bare `std::fs::read` of it succeeds with zero
    /// bytes, so without the guard the empty result reaches the parser and an
    /// unreadable *path* is reported as malformed *material* — which is exactly
    /// how `ocx package sign` came to answer 65 where `ocx package verify`
    /// answered 74 for the same `--key /dev/null`.
    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_a_regular_file_is_an_io_error() {
        let error = read_key_pem(std::path::Path::new("/dev/null")).expect_err("a device is not a key file");
        let KeyBackendError::Io(io) = &error else {
            panic!("a path refusal must not be reported as malformed material, got {error:?}");
        };
        assert!(
            io.to_string().contains("not a regular file"),
            "the refusal must name why the path was unusable: {io}"
        );
    }

    /// The size cap bounds the read of an operator-supplied path.
    ///
    /// Without it `--key /dev/zero` reads until memory runs out (CWE-400).
    /// The red is bounded deliberately — one byte past the cap, never a device:
    /// remove the cap and this file reaches the parser, which refuses it as an
    /// unopenable envelope instead, so the assertion is on *which* refusal.
    #[test]
    fn a_key_file_past_the_size_cap_is_refused_before_parsing() {
        let dir = tempfile::tempdir().expect("scratch dir");
        let path = dir.path().join("huge.key");
        std::fs::write(&path, vec![b'x'; MAX_KEY_PEM_BYTES as usize + 1]).expect("oversized key file");

        let error = read_key_pem(&path).expect_err("a file past the cap is refused");
        let KeyBackendError::MalformedKey { reason } = &error else {
            panic!("got {error:?}");
        };
        assert!(
            reason.contains("larger than"),
            "the refusal must be the cap's, not the parser's: {reason}"
        );

        // The accepting half: a file at the cap is not refused by it, so the
        // guard bounds the read rather than rejecting every key.
        let ok = dir.path().join("small.key");
        std::fs::write(&ok, vec![b'x'; 16]).expect("small key file");
        assert_eq!(read_key_pem(&ok).expect("a small file reads"), vec![b'x'; 16]);
    }

    /// `open` is the env-reading entry point, and a missing file must surface as
    /// an I/O error (exit 74) rather than as a key-parsing failure (exit 65) —
    /// the two send an operator to different places.
    #[test]
    fn opening_an_absent_key_file_is_an_io_error() {
        let missing = std::env::temp_dir().join("ocx-no-such-key-file.key");
        let error = PemKeyBackend::open(&missing).expect_err("an absent key file cannot be opened");
        assert!(matches!(error, KeyBackendError::Io(_)), "got {error:?}");
    }

    /// C-033: an `env://` variable that is not set refuses as an I/O fault
    /// (exit 74) — the same class and code as the absent key *file* above, so
    /// one `--key` mistake gets one answer whichever spelling made it.
    ///
    /// The message must name the variable: with no path in it, an operator has
    /// nothing else to go on.
    #[test]
    fn opening_an_unset_env_key_is_an_io_error_naming_the_variable() {
        let env = ocx_env::overrides::lock();
        env.remove(ocx_env::OCX_SIGNING_KEY.declaration());
        let error = PemKeyBackend::open_env("OCX_SIGNING_KEY").expect_err("an unset variable holds no key");
        let KeyBackendError::Io(io) = &error else {
            panic!("an absent key must be an I/O fault, got {error:?}");
        };
        assert_eq!(io.kind(), std::io::ErrorKind::NotFound);
        assert!(
            io.to_string().contains("OCX_SIGNING_KEY"),
            "the refusal must name the variable: {io}"
        );

        env.set(ocx_env::OCX_SIGNING_KEY.declaration(), "");
        assert!(
            matches!(PemKeyBackend::open_env("OCX_SIGNING_KEY"), Err(KeyBackendError::Io(_))),
            "an empty variable holds no key either"
        );
    }

    /// C-033: `MAX_KEY_PEM_BYTES` bounds an env-held key the way it bounds a
    /// file, and an over-cap value is a data fault (exit 65) — matching what
    /// `read_key_pem` answers for an over-cap file, not the I/O code above.
    #[test]
    fn an_oversized_env_key_is_refused_by_the_shared_cap() {
        let env = ocx_env::overrides::lock();
        let cap = usize::try_from(MAX_KEY_PEM_BYTES).expect("the cap fits a usize");
        env.set(ocx_env::OCX_SIGNING_KEY.declaration(), "k".repeat(cap + 1));
        let error = PemKeyBackend::open_env("OCX_SIGNING_KEY").expect_err("over the cap");
        let KeyBackendError::MalformedKey { reason } = &error else {
            panic!("an over-cap value is a data fault, got {error:?}");
        };
        assert!(
            reason.contains("OCX_SIGNING_KEY") && reason.contains("more than"),
            "the refusal must name the variable and the cap: {reason}"
        );
    }

    /// C-032: the source travels on the value, so an env-sourced key reports
    /// `env` and a file-sourced one still reports `file`. Signing is identical
    /// — only the reported backend differs.
    #[tokio::test]
    async fn the_reported_backend_follows_the_source_not_the_material() {
        let from_env = PemKeyBackend::from_encrypted_pem(
            GOLDEN_PRIVATE_KEY_PEM.as_bytes(),
            GOLDEN_KEY_PASSWORD,
            KeyBackendKind::Env,
        )
        .expect("the golden key decrypts");
        let from_file = PemKeyBackend::from_encrypted_pem(
            GOLDEN_PRIVATE_KEY_PEM.as_bytes(),
            GOLDEN_KEY_PASSWORD,
            KeyBackendKind::File,
        )
        .expect("the golden key decrypts");

        assert_eq!(from_env.kind(), KeyBackendKind::Env);
        assert_eq!(from_file.kind(), KeyBackendKind::File);
        assert_eq!(
            from_env.hint(),
            from_file.hint(),
            "one key, one hint — the source must not reach the bundle's key material"
        );

        let digest = sha256(MESSAGE);
        assert_eq!(
            from_env.sign_prehash(&digest).await.expect("signing"),
            from_file.sign_prehash(&digest).await.expect("signing"),
            "RFC 6979: the same key over the same digest signs identically"
        );
    }

    /// The exercised second implementation (ARCH-07). Deterministic: RFC 6979
    /// means one digest yields one signature, so a test can pin bytes.
    #[tokio::test]
    async fn the_test_double_signs_deterministically_and_verifies_under_its_own_key() {
        let backend = StubKeyBackend::fixed();
        let digest = sha256(MESSAGE);

        let first = backend.sign_prehash(&digest).await.expect("signing");
        let second = backend.sign_prehash(&digest).await.expect("signing again");
        assert_eq!(
            first, second,
            "ECDSA is RFC 6979 here, so the same digest signs identically"
        );

        sigstore::crypto::CosignVerificationKey::try_from_der(backend.public_key_der())
            .expect("the double's SPKI DER parses")
            .verify_signature(sigstore::crypto::Signature::Raw(&first), MESSAGE)
            .expect("the double's own public key verifies its signature");
    }

    /// The double stands in for the file backend, so the two must agree on the
    /// signature encoding — DER, not the fixed-width r‖s form. A divergence here
    /// makes every test that uses the double prove nothing about production.
    #[tokio::test]
    async fn the_double_and_the_file_backend_agree_on_the_signature_encoding() {
        let digest = sha256(MESSAGE);
        let from_double = StubKeyBackend::fixed().sign_prehash(&digest).await.expect("signing");
        let from_file = PemKeyBackend::from_encrypted_pem(
            GOLDEN_PRIVATE_KEY_PEM.as_bytes(),
            GOLDEN_KEY_PASSWORD,
            KeyBackendKind::File,
        )
        .expect("the golden key decrypts")
        .sign_prehash(&digest)
        .await
        .expect("signing");

        for signature in [&from_double, &from_file] {
            assert_eq!(
                signature[0], 0x30,
                "DER SEQUENCE tag expected, got {:#04x}",
                signature[0]
            );
            assert_eq!(
                usize::from(signature[1]) + 2,
                signature.len(),
                "the DER length header must cover the whole signature"
            );
        }
    }
}
