//! BLS12-381 type-3 bilinear group types and operations.

use ark_bls12_381::{Bls12_381, Fr as BlsFr, G1Projective, G2Projective};
use ark_ec::pairing::Pairing;
use ark_ec::Group;
pub use ark_ff::{Field, PrimeField, UniformRand};

pub type E = Bls12_381;
pub type G1 = G1Projective;
pub type G2 = G2Projective;
pub type GT = <E as Pairing>::TargetField;
pub type Fr = BlsFr;

/// Generator of G1 (= P in the paper).
pub fn g1_generator() -> G1 {
    G1::generator()
}

/// Generator of G2 (= P̂ in the paper).
pub fn g2_generator() -> G2 {
    G2::generator()
}

thread_local! {
    static PAIRINGS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
/// Calling-thread count. Take differences around the serial online verifier only.
pub fn pairing_count() -> u64 {
    PAIRINGS.with(std::cell::Cell::get)
}

/// Bilinear pairing e: G1 × G2 → GT.
pub fn pairing(g1: &G1, g2: &G2) -> GT {
    PAIRINGS.with(|n| n.set(n.get() + 1));
    E::pairing(*g1, *g2).0
}
