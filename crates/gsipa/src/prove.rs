use ark_ec::{CurveGroup, VariableBaseMSM};
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use gsfc::{aggregate_openings, prepare_b};
use gsipa_core::bilinear::*;
use gsipa_core::crs::CRS;
use gsipa_core::message::MessageVector;

/// Scheme 3 public instance, in the order (Y, C_A, Ĉ_b).
#[derive(Clone, Debug, PartialEq, Eq, CanonicalSerialize, CanonicalDeserialize)]
pub struct Statement {
    pub y: G1,
    pub com_a: G1,
    pub cb_hat: G2,
}

/// Scheme 3 proof only. Its instance and the CRS are separate.
#[derive(Clone, Debug, PartialEq, Eq, CanonicalSerialize, CanonicalDeserialize)]
pub struct GSIPAProof {
    pub pi_y: G1,
    pub pi_hat: G2,
}

/// Compute the double product of Scheme 3, p. 14, in additive notation.
/// For fixed i (1-based), the q bases B̂_{q+1-i+j} form a contiguous window
/// of length q. Shift that sum one position left for each next coefficient.
/// This gives q weighted terms instead of multiplying each base separately.
pub fn degree_proof(crs: &CRS, b: &[Fr]) -> G2 {
    let q = crs.q;
    assert_eq!(b.len(), q);
    let powers = &crs.g2_powers;
    let mut window: G2 = powers[q..2 * q].iter().copied().sum();
    let mut windows = Vec::with_capacity(q);
    for i in 0..q {
        if i != 0 {
            window -= powers[2 * q - i];
            window += powers[q - i];
        }
        windows.push(window);
    }
    G2::msm(&G2::normalize_batch(&windows), b).expect("one coefficient per window")
}

/// Section 6 measures proving with C_A already committed and includes Ĉ_b.
/// Y is a public input and can be computed separately by `gsfc::evaluate`.
/// Returns (proof, supplied C_A, computed Ĉ_b) for the existing callers.
pub fn prove(
    crs: &CRS,
    msg_vec: &MessageVector,
    b: &[Fr],
    r: &Fr,
    com_a: &G1,
) -> (GSIPAProof, G1, G2) {
    assert_eq!(msg_vec.messages.len(), crs.q);
    assert_eq!(b.len(), crs.q);
    debug_assert_eq!(
        msg_vec
            .messages
            .iter()
            .fold(crs.g1_base * *r, |a, msg| a + msg.m1),
        *com_a
    );
    let cb_hat = prepare_b(crs, b);
    let pi_y = aggregate_openings(crs, msg_vec, b, r);
    let pi_hat = degree_proof(crs, b);
    (GSIPAProof { pi_y, pi_hat }, *com_a, cb_hat)
}
