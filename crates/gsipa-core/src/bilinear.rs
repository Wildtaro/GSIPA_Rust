use ark_bls12_381::{Bls12_381, Fr as BlsFr, G1Projective, G2Projective};
use ark_ec::pairing::Pairing;
use ark_ec::Group;

/// BLS12-381 bilinear group type aliases.
pub type E = Bls12_381;
pub type G1 = G1Projective;
pub type G2 = G2Projective;
pub type GT = <E as Pairing>::TargetField;
pub type Fr = BlsFr;

/// Returns the standard generator of G1 (P in the paper).
pub fn g1_generator() -> G1 {
    G1::generator()
}

/// Returns the standard generator of G2 (P̂ in the paper).
pub fn g2_generator() -> G2 {
    G2::generator()
}

/// Compute the bilinear pairing e(g1, g2) → GT.
pub fn pairing(g1: &G1, g2: &G2) -> GT {
    E::pairing(*g1, *g2).0
}
