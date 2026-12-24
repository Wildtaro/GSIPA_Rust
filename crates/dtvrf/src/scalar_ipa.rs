//! Scalar variant used in §6, following the opening in §4.1 and the
//! second (degree) equation of Scheme 3. Commitments belong to the statement.
use ark_ec::{CurveGroup, VariableBaseMSM};
use ark_ff::{Field, PrimeField, Zero};
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use gsipa_core::bilinear::*;
use gsipa_core::crs::CRS;

#[derive(Clone, Debug, PartialEq, Eq, CanonicalSerialize, CanonicalDeserialize)]
pub struct ScalarIPAProof {
    pub pi: G1,
    pub pi_hat: G2,
}

/// C_a = sum_i a_i B_i, with 1-based CRS indices.
pub fn commit_scalar(crs: &CRS, a: &[Fr]) -> G1 {
    assert_eq!(a.len(), crs.q);
    let bases: Vec<_> = (1..=crs.q)
        .map(|i| *crs.g1_power(i).expect("missing commitment power"))
        .collect();
    G1::msm(&G1::normalize_batch(&bases), a).expect("one base per coefficient")
}

/// Ĉ_b uses the same reversed powers as the scalar input of Scheme 3.
pub fn commit_scalar_g2(crs: &CRS, b: &[Fr]) -> G2 {
    gsfc::prepare_b(crs, b)
}

/// For A(X) = sum_i a_i X^i and B(X) = sum_j b_j X^(q+1-j), the
/// coefficient of degree q+1 in A(X)B(X) equals z = ⟨a,b⟩. Compute the
/// off-diagonal terms using public powers only. Collect equal degrees
/// before the MSM, so there are at most 2q-2 G1 bases and O(q²) field work.
pub fn prove_scalar_ipa(crs: &CRS, a: &[Fr], b: &[Fr]) -> (ScalarIPAProof, Fr) {
    let q = crs.q;
    assert_eq!(a.len(), q);
    assert_eq!(b.len(), q);
    let mut coefficients = vec![Fr::zero(); 2 * q + 1];
    for (i, ai) in a.iter().enumerate() {
        if ai.is_zero() {
            continue;
        }
        for (j, bj) in b.iter().enumerate() {
            if !bj.is_zero() {
                coefficients[q + 1 + i - j] += *ai * bj;
            }
        }
    }
    let z = coefficients[q + 1];
    let mut bases = Vec::new();
    let mut scalars = Vec::new();
    for (degree, coefficient) in coefficients.into_iter().enumerate().skip(2) {
        if degree != q + 1 && !coefficient.is_zero() {
            bases.push(*crs.g1_power(degree).expect("missing opening power"));
            scalars.push(coefficient);
        }
    }
    let pi = if bases.is_empty() {
        G1::zero()
    } else {
        G1::msm(&G1::normalize_batch(&bases), &scalars).expect("one base per coefficient")
    };
    let pi_hat = gsipa::degree_proof(crs, b);
    (ScalarIPAProof { pi, pi_hat }, z)
}

/// The CRS precomputes e(g1_base, B̂_{q+1}) and sum_{j=1}^q B_j.
pub fn verify_scalar_ipa(
    crs: &CRS,
    com_a: &G1,
    com_b: &G2,
    z: &Fr,
    proof: &ScalarIPAProof,
) -> bool {
    pairing(com_a, com_b) == pairing(&proof.pi, &g2_generator()) * crs.gt_q1.pow(z.into_bigint())
        && pairing(&crs.sum_g1_first_q, com_b) == pairing(&crs.g1_base, &proof.pi_hat)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ark_ff::UniformRand;
    use rand::{rngs::StdRng, SeedableRng};

    #[test]
    fn scalar_proof_matches_direct_formula_and_round_trips() {
        let mut rng = StdRng::seed_from_u64(410);
        for q in [1, 3, 8] {
            let base = g1_generator() * Fr::from(9u64);
            let (crs, _) = CRS::generate_with_base(q, base, &mut rng);
            let a: Vec<_> = (0..q).map(|_| Fr::rand(&mut rng)).collect();
            let b: Vec<_> = (0..q).map(|_| Fr::rand(&mut rng)).collect();
            let (proof, z) = prove_scalar_ipa(&crs, &a, &b);
            let mut pi = G1::zero();
            let mut pi_hat = G2::zero();
            for (i, ai) in a.iter().enumerate() {
                for (j, bj) in b.iter().enumerate() {
                    let index = q + 1 - j + i;
                    if i != j {
                        pi += *crs.g1_power(index).unwrap() * (*ai * bj);
                    }
                    pi_hat += *crs.g2_power(index).unwrap() * bj;
                }
            }
            assert_eq!(proof, ScalarIPAProof { pi, pi_hat });
            assert_eq!(z, a.iter().zip(&b).map(|(a, b)| *a * b).sum::<Fr>());

            let mut bytes = Vec::new();
            proof.serialize_compressed(&mut bytes).unwrap();
            assert_eq!(bytes.len(), 144);
            let mut encoded = bytes.as_slice();
            let decoded = ScalarIPAProof::deserialize_compressed(&mut encoded).unwrap();
            assert!(encoded.is_empty());
            let ca = commit_scalar(&crs, &a);
            let cb = commit_scalar_g2(&crs, &b);
            assert!(verify_scalar_ipa(&crs, &ca, &cb, &z, &decoded));
            assert!(!verify_scalar_ipa(
                &crs,
                &ca,
                &cb,
                &(z + Fr::from(1u64)),
                &decoded
            ));
        }
    }
}
