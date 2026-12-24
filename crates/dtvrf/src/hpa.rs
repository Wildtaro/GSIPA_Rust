//! Hadamard product via the two scalar IPAs of §5.1 (p. 17).
use crate::scalar_ipa::{commit_scalar, prove_scalar_ipa, verify_scalar_ipa, ScalarIPAProof};
use ark_ff::{One, PrimeField};
use ark_serialize::CanonicalSerialize;
use gsipa_core::bilinear::*;
use gsipa_core::crs::CRS;
use sha2::{Digest, Sha512};

/// The paper derives β from a random oracle without specifying an encoding.
/// Here the transcript uses a domain tag, q, the two G2 commitments u and b,
/// then the q challenge scalars regenerated from R, all in this fixed order.
fn weights(crs: &CRS, com_u: &G2, com_b: &G2, r: &[Fr]) -> (Vec<Fr>, Vec<Fr>) {
    assert_eq!(r.len(), crs.q);
    let mut transcript = Vec::new();
    transcript.extend_from_slice(b"GSIPA/DT-VRF/HPA/beta/v1");
    transcript.extend_from_slice(&(crs.q as u64).to_le_bytes());
    com_u.serialize_compressed(&mut transcript).unwrap();
    com_b.serialize_compressed(&mut transcript).unwrap();
    for ri in r {
        ri.serialize_compressed(&mut transcript).unwrap();
    }
    let beta = Fr::from_le_bytes_mod_order(&Sha512::digest(transcript));
    let mut power = Fr::one();
    let mut monomials = Vec::with_capacity(crs.q);
    let mut gamma = Vec::with_capacity(crs.q);
    for ri in r {
        monomials.push(power);
        gamma.push(power * ri);
        power *= beta;
    }
    (monomials, gamma)
}

/// Share the same commitments to u and b used in the aggregate-key
/// and threshold arguments. Both are in G2, so the known weights occupy
/// the first input of each scalar IPA.
pub fn prove_hadamard(
    crs: &CRS,
    b: &[Fr],
    u: &[Fr],
    r: &[Fr],
    com_u: &G2,
    com_b: &G2,
) -> (ScalarIPAProof, ScalarIPAProof, Fr) {
    let (monomials, gamma) = weights(crs, com_u, com_b, r);
    let (proof_u, z) = prove_scalar_ipa(crs, &monomials, u);
    let (proof_b, z_b) = prove_scalar_ipa(crs, &gamma, b);
    assert_eq!(z, z_b, "the two inner products must agree");
    (proof_u, proof_b, z)
}

/// Verify ⟨(1,β,…),u⟩ = ⟨r ◦ (1,β,…),b⟩ = z. Challenge generation
/// and the two public G1 commitments are part of verification.
pub fn verify_hadamard(
    crs: &CRS,
    com_u: &G2,
    com_b: &G2,
    r: &[Fr],
    proof_u: &ScalarIPAProof,
    proof_b: &ScalarIPAProof,
    z: &Fr,
) -> bool {
    if r.len() != crs.q {
        return false;
    }
    let (monomials, gamma) = weights(crs, com_u, com_b, r);
    verify_scalar_ipa(crs, &commit_scalar(crs, &monomials), com_u, z, proof_u)
        && verify_scalar_ipa(crs, &commit_scalar(crs, &gamma), com_b, z, proof_b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scalar_ipa::commit_scalar_g2;
    use ark_ff::UniformRand;
    use rand::{rngs::StdRng, SeedableRng};

    #[test]
    fn hadamard_reuses_public_commitments() {
        let mut rng = StdRng::seed_from_u64(510);
        for q in [1, 5, 8] {
            let (crs, _) = CRS::generate(q, &mut rng);
            let b: Vec<_> = (0..q).map(|i| Fr::from((i % 2 == 0) as u64)).collect();
            let r: Vec<_> = (0..q).map(|_| Fr::rand(&mut rng)).collect();
            let u: Vec<_> = b.iter().zip(&r).map(|(bi, ri)| *bi * ri).collect();
            let com_u = commit_scalar_g2(&crs, &u);
            let com_b = commit_scalar_g2(&crs, &b);
            let (p1, p2, z) = prove_hadamard(&crs, &b, &u, &r, &com_u, &com_b);
            let (powers, gamma) = weights(&crs, &com_u, &com_b, &r);
            assert_eq!(powers[0], Fr::one());
            for i in 1..q {
                assert_eq!(powers[i], powers[i - 1] * powers[1]);
            }
            for i in 0..q {
                assert_eq!(gamma[i], powers[i] * r[i]);
            }
            assert_eq!(z, powers.iter().zip(&u).map(|(w, v)| *w * v).sum::<Fr>());
            assert!(verify_hadamard(&crs, &com_u, &com_b, &r, &p1, &p2, &z));
        }
    }
}
