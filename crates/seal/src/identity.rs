//! Long-term device identity: an Ed25519 key pair that signs requests and
//! sealed keys, so others can notice when a known computer's key changes.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::Error;

/// This computer's private identity. Persist it with [`Identity::to_bytes`]
/// under OS protection (DPAPI on Windows); the key is zeroized on drop.
pub struct Identity {
    signing: SigningKey,
}

impl Identity {
    pub fn generate() -> Self {
        let mut seed = Zeroizing::new([0; 32]);
        OsRng.fill_bytes(&mut *seed);
        Self::from_bytes(&seed)
    }

    pub fn from_bytes(bytes: &[u8; 32]) -> Self {
        Self { signing: SigningKey::from_bytes(bytes) }
    }

    pub fn to_bytes(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(self.signing.to_bytes())
    }

    pub fn public(&self) -> PublicIdentity {
        PublicIdentity(self.signing.verifying_key().to_bytes())
    }

    pub(crate) fn sign(&self, domain: &[u8], body: &[u8]) -> [u8; 64] {
        self.signing.sign(&[domain, body].concat()).to_bytes()
    }
}

/// A computer's public identity, safe to show and store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PublicIdentity(pub(crate) [u8; 32]);

impl PublicIdentity {
    pub fn from_bytes(bytes: [u8; 32]) -> Result<Self, Error> {
        VerifyingKey::from_bytes(&bytes).map_err(|_| Error::Malformed)?;
        Ok(Self(bytes))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Short stable id for logs and continuity records (first 8 bytes of SHA-256, hex).
    pub fn fingerprint(&self) -> String {
        Sha256::digest(self.0)[..8].iter().map(|b| format!("{b:02x}")).collect()
    }

    pub(crate) fn verify(&self, domain: &[u8], body: &[u8], signature: &[u8; 64]) -> Result<(), Error> {
        let key = VerifyingKey::from_bytes(&self.0).map_err(|_| Error::Malformed)?;
        key.verify_strict(&[domain, body].concat(), &Signature::from_bytes(signature))
            .map_err(|_| Error::BadSignature)
    }
}

#[test]
fn persisted_identity_is_stable() {
    let id = Identity::from_bytes(&[42; 32]);
    // Recorded with ed25519-dalek 2.2.0 before upgrading.
    assert_eq!(id.public().as_bytes(), &[25, 127, 107, 35, 225, 108, 133, 50, 198, 171, 200, 56, 250, 205, 94, 167, 137, 190, 12, 118, 178, 146, 3, 52, 3, 155, 250, 139, 61, 54, 141, 97]);
    assert_eq!(id.sign(b"test", b"continuity"), [32, 5, 71, 143, 86, 226, 25, 136, 1, 248, 34, 81, 107, 8, 174, 92, 83, 141, 51, 62, 199, 100, 208, 142, 10, 176, 173, 8, 67, 96, 239, 83, 220, 153, 171, 19, 138, 145, 237, 96, 218, 222, 136, 18, 159, 246, 10, 39, 197, 208, 220, 25, 124, 246, 37, 132, 146, 102, 145, 190, 227, 190, 42, 3]);
}
