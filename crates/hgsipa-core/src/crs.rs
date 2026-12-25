//! Universal public parameters of Eq. (1) and their cached canonical identifier.
use crate::{bilinear::*, error::Error};
use ark_serialize::CanonicalSerialize;
use rand::Rng;
use sha3::{Digest, Sha3_256};

/// Immutable so the cached identifier always describes the public powers.
#[derive(Clone, Debug)]
pub struct CRS {
    n: usize,
    g1_powers: Vec<Option<G1>>,
    g2_powers: Vec<G2>,
    id: [u8; 32],
}

/// Local simulator state for Appendix A.7, never included in the public CRS.
pub struct Trapdoor {
    pub alpha: Fr,
}

pub(crate) fn check_capacity(n: usize) -> Result<(), Error> {
    if !(2..=(usize::MAX - 1) / 2).contains(&n) {
        return Err(Error::CapacityExceeded {
            detail: "N >= 2 and 2N + 1 must fit usize".into(),
        });
    }
    Ok(())
}

impl CRS {
    /// Setup for ordinary protocols. Only public parameters are returned.
    pub fn generate<R: Rng>(n: usize, rng: &mut R) -> Result<Self, Error> {
        Self::generate_for_simulation(n, rng).map(|(crs, _)| crs)
    }

    /// Appendix A.7 setup with the same distribution as ordinary setup.
    pub fn generate_for_simulation<R: Rng>(
        n: usize,
        rng: &mut R,
    ) -> Result<(Self, Trapdoor), Error> {
        check_capacity(n)?;
        let capacity = 2 * n + 1;
        let allocation_error = |_| Error::CapacityExceeded {
            detail: "cannot allocate CRS powers".into(),
        };
        let mut g1_powers = Vec::new();
        let mut g2_powers = Vec::new();
        g1_powers
            .try_reserve_exact(capacity)
            .map_err(allocation_error)?;
        g2_powers
            .try_reserve_exact(capacity)
            .map_err(allocation_error)?;

        let alpha = loop {
            let x = Fr::rand(rng);
            if x != Fr::ZERO {
                break x;
            }
        };
        let mut b = g1_generator();
        let mut b_hat = g2_generator();
        for i in 0..capacity {
            if i > 0 {
                b *= alpha;
                b_hat *= alpha;
            }
            g1_powers.push((i != n + 1).then_some(b));
            g2_powers.push(b_hat);
        }

        // Canonical Eq. (1) order, first G1 excluding N+1, then all G2.
        let mut hash = Sha3_256::new();
        hash.update(b"HGSIPA/crs/v1");
        hash.update((n as u64).to_le_bytes());
        for point in g1_powers.iter().flatten() {
            point
                .serialize_compressed(&mut hash)
                .expect("in-memory digest");
        }
        for point in &g2_powers {
            point
                .serialize_compressed(&mut hash)
                .expect("in-memory digest");
        }
        Ok((
            Self {
                n,
                g1_powers,
                g2_powers,
                id: hash.finalize().into(),
            },
            Trapdoor { alpha },
        ))
    }

    pub fn n(&self) -> usize {
        self.n
    }
    pub fn id(&self) -> &[u8; 32] {
        &self.id
    }

    /// Returns None at the unpublished power N+1 or outside 0..=2N.
    pub fn g1_power(&self, i: usize) -> Option<&G1> {
        self.g1_powers.get(i).and_then(Option::as_ref)
    }
    pub fn g2_power(&self, i: usize) -> Option<&G2> {
        self.g2_powers.get(i)
    }

    pub fn b_n_g1(&self) -> Result<&G1, Error> {
        self.g1_power(self.n).ok_or(Error::HoleAccessed)
    }
    pub fn b_n1_hat(&self) -> Result<&G2, Error> {
        self.checked_g2(self.n + 1)
    }
    pub fn b_2n_hat(&self) -> Result<&G2, Error> {
        self.checked_g2(2 * self.n)
    }
    pub fn b_2n_minus_1_hat(&self) -> Result<&G2, Error> {
        self.checked_g2(2 * self.n - 1)
    }

    fn checked_g2(&self, idx: usize) -> Result<&G2, Error> {
        self.g2_power(idx).ok_or(Error::IndexOutOfRange {
            idx,
            max: 2 * self.n,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{rngs::StdRng, SeedableRng};

    #[test]
    fn capacity_bounds() {
        let mut rng = StdRng::seed_from_u64(11);
        for n in [0, 1, usize::MAX / 2, usize::MAX] {
            assert!(matches!(
                CRS::generate(n, &mut rng),
                Err(Error::CapacityExceeded { .. })
            ));
        }
        assert_eq!(CRS::generate(2, &mut rng).unwrap().n(), 2);
    }

    #[test]
    fn public_power_ranges() {
        let n = 8;
        let crs = CRS::generate(n, &mut StdRng::seed_from_u64(12)).unwrap();
        for i in 0..=2 * n {
            assert_eq!(crs.g1_power(i).is_some(), i != n + 1);
            assert!(crs.g2_power(i).is_some());
        }
        assert!(crs.g1_power(2 * n + 1).is_none());
        assert!(crs.g2_power(2 * n + 1).is_none());
        assert_eq!(crs.g1_power(0), Some(&g1_generator()));
        assert_eq!(crs.g2_power(0), Some(&g2_generator()));
    }

    #[test]
    fn setup_and_simulation_share_the_same_canonical_public_encoding() {
        let n = 5;
        let crs = CRS::generate(n, &mut StdRng::seed_from_u64(13)).unwrap();
        let (sim, td) = CRS::generate_for_simulation(n, &mut StdRng::seed_from_u64(13)).unwrap();
        assert_ne!(td.alpha, Fr::ZERO);
        assert_eq!(crs.id(), sim.id());
        let mut bytes = b"HGSIPA/crs/v1".to_vec();
        bytes.extend_from_slice(&(n as u64).to_le_bytes());
        for power in (0..=2 * n).filter(|&i| i != n + 1) {
            crs.g1_power(power)
                .unwrap()
                .serialize_compressed(&mut bytes)
                .unwrap();
        }
        for power in 0..=2 * n {
            crs.g2_power(power)
                .unwrap()
                .serialize_compressed(&mut bytes)
                .unwrap();
        }
        assert_eq!(crs.id(), &<[u8; 32]>::from(Sha3_256::digest(bytes)));
    }
}
