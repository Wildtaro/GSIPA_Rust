use crate::bilinear::*;
use ark_ff::{UniformRand, Zero};
use rand::Rng;

/// The q-DHE Common Reference String for GSFC and GSIPA.
///
/// Structure (from the paper, Definition 11 and Scheme 1):
/// - G1: B_1 = P^{α^1}, ..., B_q = P^{α^q},
///   missing power at α^{q+1},
///   B_{q+2} = P^{α^{q+2}}, ..., B_{2q} = P^{α^{2q}}
/// - G2: B̂_1 = P̂^{α^1}, ..., B̂_{2q} = P̂^{α^{2q}}
/// - GT: g_t^{α^{q+1}} = e(P, P̂)^{α^{q+1}}
/// - sum_g1_first_q: ∏_{j=1}^{q} P^{α^j}  (precomputed for GSIPA verification)
#[derive(Clone, Debug)]
pub struct CRS {
    /// P in Schemes 1 and 3, S for the public-key commitment in Scheme 4.
    pub g1_base: G1,
    /// G1 powers, covering indices 1..2q.
    /// g1_powers[i-1] = P^{α^i} for i ≠ q+1; g1_powers[q] = None (the hole).
    pub g1_powers: Vec<Option<G1>>,
    /// G2 powers: g2_powers[i-1] = P̂^{α^i} for i = 1..2q.
    pub g2_powers: Vec<G2>,
    /// GT element: e(P, P̂)^{α^{q+1}}.
    pub gt_q1: GT,
    /// Precomputed ∏_{j=1}^{q} P^{α^j} in G1 (used in GSIPA degree check).
    pub sum_g1_first_q: G1,
    /// The vector size parameter q.
    pub q: usize,
}

/// Optional trapdoor from Scheme 1. The setup scalar is not returned.
/// Must NOT be included in the public CRS.
pub struct Trapdoor {
    /// B_{q+1} = P^{α^{q+1}} in G1.
    pub b_q1_g1: G1,
}

impl CRS {
    /// Generate a q-DHE CRS of size q.
    ///
    /// Returns (CRS, Trapdoor). The trapdoor should be securely discarded
    /// or managed via MPC/updatable CRS techniques.
    pub fn generate<R: Rng>(q: usize, rng: &mut R) -> (Self, Trapdoor) {
        Self::generate_with_base(q, g1_generator(), rng)
    }

    pub fn generate_with_base<R: Rng>(q: usize, g1_base: G1, rng: &mut R) -> (Self, Trapdoor) {
        let mut alpha = Fr::rand(rng);
        while alpha.is_zero() {
            alpha = Fr::rand(rng);
        }
        Self::build(q, g1_base, alpha)
    }

    /// Generate CRS with a given alpha value (useful for testing).
    pub fn generate_with_alpha(q: usize, alpha: Fr) -> (Self, Trapdoor) {
        Self::build(q, g1_generator(), alpha)
    }

    fn build(q: usize, p: G1, alpha: Fr) -> (Self, Trapdoor) {
        assert!(q > 0 && q <= usize::MAX / 2, "invalid vector dimension");
        assert!(
            !p.is_zero() && !alpha.is_zero(),
            "nonzero setup elements required"
        );
        let p_hat = g2_generator();

        let mut g1_powers: Vec<Option<G1>> = Vec::with_capacity(2 * q);
        let mut g2_powers: Vec<G2> = Vec::with_capacity(2 * q);

        // Compute α^i iteratively for i = 1..2q
        let mut alpha_pow_g1 = p;
        let mut alpha_pow_g2 = p_hat;
        let mut b_q1_g1 = G1::default();

        for i in 1..=2 * q {
            alpha_pow_g1 *= alpha; // P^{α^i}
            alpha_pow_g2 *= alpha; // P̂^{α^i}

            if i == q + 1 {
                // The "hole" — store None in CRS, save in trapdoor
                g1_powers.push(None);
                b_q1_g1 = alpha_pow_g1;
            } else {
                g1_powers.push(Some(alpha_pow_g1));
            }
            g2_powers.push(alpha_pow_g2);
        }

        // GT element: e(P, P̂)^{α^{q+1}}
        let gt_q1 = pairing(&p, &g2_powers[q]); // g2_powers[q] = P̂^{α^{q+1}} (0-indexed)

        // Precompute sum_g1_first_q = ∏_{j=1}^{q} P^{α^j}
        let sum_g1_first_q = g1_powers[..q].iter().flatten().copied().sum();

        let trapdoor = Trapdoor { b_q1_g1 };

        (
            Self {
                g1_base: p,
                g1_powers,
                g2_powers,
                gt_q1,
                sum_g1_first_q,
                q,
            },
            trapdoor,
        )
    }

    /// Get B_i = P^{α^i} in G1 for i = 1..2q (1-indexed).
    /// Returns None if i == q+1 (the hole).
    pub fn g1_power(&self, i: usize) -> Option<&G1> {
        if i == 0 || i > 2 * self.q {
            return None;
        }
        self.g1_powers.get(i - 1).and_then(|o| o.as_ref())
    }

    /// Get B̂_i = P̂^{α^i} in G2 for i = 1..2q (1-indexed).
    pub fn g2_power(&self, i: usize) -> Option<&G2> {
        if i == 0 || i > 2 * self.q {
            return None;
        }
        self.g2_powers.get(i - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::thread_rng;

    #[test]
    fn test_crs_generation() {
        let mut rng = thread_rng();
        let q = 10;
        let (crs, _td) = CRS::generate(q, &mut rng);

        assert_eq!(crs.q, q);
        assert_eq!(crs.g1_powers.len(), 2 * q);
        assert_eq!(crs.g2_powers.len(), 2 * q);

        // The hole should be at position q (0-indexed), i.e., B_{q+1} (1-indexed)
        assert!(crs.g1_powers[q].is_none());

        // G1 powers before and after the hole should be Some
        assert!(crs.g1_powers[0].is_some());
        assert!(crs.g1_powers[q - 1].is_some());
        if q + 1 < 2 * q {
            assert!(crs.g1_powers[q + 1].is_some());
        }

        // G2 powers: all 2q positions should have valid elements
        assert_eq!(crs.g2_powers.len(), 2 * q);

        // g1_power/g2_power accessors
        assert!(crs.g1_power(1).is_some());
        assert!(crs.g1_power(q + 1).is_none()); // the hole
        assert!(crs.g1_power(q + 2).is_some());
        assert!(crs.g2_power(1).is_some());
        assert!(crs.g2_power(2 * q).is_some());

        // sum_g1_first_q should be non-zero
        assert_ne!(crs.sum_g1_first_q, G1::default());
    }
}
