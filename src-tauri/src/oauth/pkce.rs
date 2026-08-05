use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use rand::{rngs::OsRng, RngCore};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, ZeroizeOnDrop};

const VERIFIER_BYTES: usize = 64;
const STATE_BYTES: usize = 32;

#[derive(Debug, Zeroize, ZeroizeOnDrop)]
pub struct PkceMaterial {
    verifier: String,
    challenge: String,
    state: String,
}

impl PkceMaterial {
    pub fn generate() -> Self {
        let verifier = random_base64url(VERIFIER_BYTES);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let state = random_base64url(STATE_BYTES);
        Self {
            verifier,
            challenge,
            state,
        }
    }

    pub fn verifier(&self) -> &str {
        &self.verifier
    }

    pub fn challenge(&self) -> &str {
        &self.challenge
    }

    pub fn state(&self) -> &str {
        &self.state
    }

    pub fn validate_state(&self, candidate: &str) -> bool {
        candidate.len() == self.state.len() && candidate.as_bytes() == self.state.as_bytes()
    }
}

fn random_base64url(bytes: usize) -> String {
    let mut random = vec![0_u8; bytes];
    OsRng.fill_bytes(&mut random);
    let encoded = URL_SAFE_NO_PAD.encode(&random);
    random.zeroize();
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_rfc_7636_s256_material() {
        let first = PkceMaterial::generate();
        let second = PkceMaterial::generate();

        assert!((43..=128).contains(&first.verifier().len()));
        assert_eq!(
            first.challenge(),
            URL_SAFE_NO_PAD.encode(Sha256::digest(first.verifier().as_bytes()))
        );
        assert!(!first.verifier().contains('='));
        assert!(!first.challenge().contains('='));
        assert!(!first.state().contains('='));
        assert_ne!(first.verifier(), second.verifier());
        assert_ne!(first.state(), second.state());
        assert!(first.validate_state(first.state()));
        assert!(!first.validate_state(second.state()));
    }
}
