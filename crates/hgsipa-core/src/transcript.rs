//! Versioned Fiat–Shamir byte encoding. See docs/PROTOCOL.md.
use crate::bilinear::Fr;
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use sha3::{Digest, Sha3_256};

#[derive(Clone)]
pub struct Transcript(Vec<u8>);

impl Transcript {
    /// The statement digest is already computed over the complete ordered public input.
    pub fn new(domain: &'static [u8], crs_id: &[u8; 32], statement: &[u8; 32]) -> Self {
        let mut bytes = b"HGSIPA/v1".to_vec();
        bytes.push(
            domain
                .len()
                .try_into()
                .expect("protocol domain < 256 bytes"),
        );
        bytes.extend(domain);
        bytes.extend(crs_id);
        bytes.extend(statement);
        Self(bytes)
    }

    #[must_use]
    pub fn append<T: CanonicalSerialize>(mut self, value: &T) -> Self {
        value.serialize_compressed(&mut self.0).expect("Vec write");
        self
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }

    // A canonical 32-byte field encoding yields an unbiased sample on acceptance.
    fn sample(&self, slot: u8) -> Fr {
        let mut prefix = Sha3_256::new();
        prefix.update(&self.0);
        prefix.update([slot]);
        for counter in 0u64.. {
            let digest = prefix
                .clone()
                .chain_update(counter.to_le_bytes())
                .finalize();
            if let Ok(x) = Fr::deserialize_compressed(&digest[..]) {
                if slot == 0 || x != Fr::default() {
                    return x;
                }
            }
        }
        unreachable!("Fiat–Shamir counter exhausted")
    }

    /// Single field element (zero permitted).
    pub fn challenge(self) -> Fr {
        self.sample(0)
    }

    /// Independent nonzero coefficients for the three pairing equations.
    pub fn triple(self) -> (Fr, Fr, Fr) {
        (self.sample(1), self.sample(2), self.sample(3))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bilinear::PrimeField;

    #[test]
    fn independent_known_answers() {
        // docs/PROTOCOL.md describes the independent Python reference.
        let t = Transcript::new(b"H_row", &[1; 32], &[2; 32]).append(&42u64);
        let (x, y, z) = t.clone().triple();
        let got = [t.challenge(), x, y, z].map(|s| s.into_bigint().to_string());
        assert_eq!(
            got,
            [
                "3561963443403114136254832450592880391188623036179707766201624273347659518807",
                "29165096766901967938541241425108589366750712242442926818557571970916463328105",
                "46741018053886774054161498216244998529486682393075131820122505263821606613031",
                "14601327347927732029744603408856664798644083247159148452175073183454355944407"
            ]
        );
    }
}
