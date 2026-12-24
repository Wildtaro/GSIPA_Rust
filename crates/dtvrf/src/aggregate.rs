//! Scheme 4. Aggregate the public outputs or independently prove with partial proofs.
//! The joint Table 4 path shares the transcript, challenge vector and aggregate key.
use crate::{
    eval::PartyEval,
    hpa::prove_hadamard,
    keygen::Registry,
    scalar_ipa::{commit_scalar_g2, prove_scalar_ipa, ScalarIPAProof},
};
use ark_ff::{Field, One, PrimeField, Zero};
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use gsipa::GSIPAProof;
use gsipa_core::{g1_generator, pairing, Error, Fr, CRS, G1, G2, GT};
use sha2::{Digest, Sha256, Sha512};

/// (avk, Π, π', R). The output ỹ is a separate public value.
/// Commitments to the registered keys and weights stay in RegistryKey.
/// The four IPAs use the same two scalar commitments for b and u.
#[derive(Clone, Debug, CanonicalSerialize, CanonicalDeserialize)]
pub struct DTVRFAggProof {
    pub avk: G1,
    pub com_b: G2,
    pub com_u: G2,
    pub gsipa_proof: GSIPAProof,
    pub threshold_proof: ScalarIPAProof,
    pub hpa1: ScalarIPAProof,
    pub hpa2: ScalarIPAProof,
    pub z_hpa: Fr,
    pub pi_prime: G2,
    pub r_seed: [u8; 32],
}

/// Local encoding of H̃. The i-th coordinate always refers to registry position i.
pub fn derive_challenge(seed: &[u8; 32], q: usize) -> Vec<Fr> {
    (1..=q)
        .map(|i| {
            let hash = Sha512::new()
                .chain_update(b"GSIPA/DT-VRF/coeff/v1")
                .chain_update(seed)
                .chain_update((i as u64).to_le_bytes())
                .finalize();
            Fr::from_le_bytes_mod_order(&hash)
        })
        .collect()
}

/// Local witness data only. No length-q vectors are sent to AggVerify.
struct Aggregation {
    avk: G1,
    seed: [u8; 32],
    r: Vec<Fr>,
    b: Vec<Fr>,
    u: Vec<Fr>,
}

fn prepare(
    crs: &CRS,
    x: &[u8],
    registry: &Registry,
    values: &[(usize, GT)],
) -> Result<Aggregation, Error> {
    if values.is_empty()
        || values.len() > crs.q
        || registry.messages.messages.len() != crs.q
        || registry.weights.len() != crs.q
    {
        return Err(Error::InvalidMessage("incorrect participant count".into()));
    }
    // G̃_ℓ(x, vk_j1, ..., vk_jℓ, y_j1, ..., y_jℓ). Fixed-width coordinates,
    // lengths and domain strings are local serialization conventions.
    let mut transcript = Vec::new();
    transcript.extend_from_slice(b"GSIPA/DT-VRF/seed/v1");
    transcript.extend_from_slice(&(x.len() as u64).to_le_bytes());
    transcript.extend_from_slice(x);
    transcript.extend_from_slice(&(values.len() as u64).to_le_bytes());
    let mut b = vec![Fr::zero(); crs.q];
    for &(i, _) in values {
        if i == 0 || i > crs.q {
            return Err(Error::IndexOutOfBounds {
                index: i,
                bound: crs.q,
            });
        }
        if !b[i - 1].is_zero() {
            return Err(Error::InvalidMessage("duplicate participant".into()));
        }
        b[i - 1] = Fr::one();
        registry.messages.messages[i - 1]
            .m0
            .serialize_compressed(&mut transcript)
            .unwrap();
    }
    for (_, y) in values {
        y.serialize_compressed(&mut transcript).unwrap();
    }
    let seed = Sha256::digest(transcript).into();
    let r = derive_challenge(&seed, crs.q);
    let mut u = vec![Fr::zero(); crs.q];
    let mut avk = G1::zero();
    for &(i, _) in values {
        u[i - 1] = r[i - 1];
        avk += registry.messages.messages[i - 1].m0 * r[i - 1];
    }
    Ok(Aggregation { avk, seed, r, b, u })
}

fn image(inputs: &Aggregation, values: &[(usize, GT)]) -> GT {
    values.iter().fold(GT::one(), |y, (i, yi)| {
        y * yi.pow(inputs.r[i - 1].into_bigint())
    })
}

/// Scheme 4 Agg, using only the partial images and registered public data.
pub fn agg(
    crs: &CRS,
    x: &[u8],
    registry: &Registry,
    values: &[(usize, GT)],
) -> Result<(G1, GT), Error> {
    let inputs = prepare(crs, x, registry, values)?;
    Ok((inputs.avk, image(&inputs, values)))
}

fn prove(
    crs: &CRS,
    registry: &Registry,
    inputs: Aggregation,
    shares: &[(usize, G2)],
    threshold: Fr,
) -> Result<DTVRFAggProof, Error> {
    let Aggregation { avk, seed, r, b, u } = inputs;
    // The implementation follows the four-IPA instantiation described in §6.
    // b is the indicator vector constructed in prepare(), with one contribution
    // per position. No additional bit proof is assumed or included here.
    let (threshold_proof, t) = prove_scalar_ipa(crs, &registry.weights, &b);
    if t != threshold {
        return Err(Error::InvalidMessage(
            "participant weights do not sum to t".into(),
        ));
    }
    let pi_prime = shares
        .iter()
        .fold(G2::zero(), |pi, (i, partial)| pi + *partial * r[i - 1]);
    let (gsipa_proof, _, com_u) = gsipa::prove(
        crs,
        &registry.messages,
        &u,
        &registry.randomizer,
        &registry.vk.com_vk,
    );
    let com_b = commit_scalar_g2(crs, &b);
    let (hpa1, hpa2, z_hpa) = prove_hadamard(crs, &b, &u, &r, &com_u, &com_b);
    Ok(DTVRFAggProof {
        avk,
        com_b,
        com_u,
        gsipa_proof,
        threshold_proof,
        hpa1,
        hpa2,
        z_hpa,
        pi_prime,
        r_seed: seed,
    })
}

fn images(shares: &[(usize, G2)]) -> Vec<(usize, GT)> {
    let p = g1_generator();
    shares.iter().map(|(i, pi)| (*i, pairing(&p, pi))).collect()
}

/// Scheme 4 AggProve. Recompute the partial images from the partial proofs.
pub fn agg_prove(
    crs: &CRS,
    x: &[u8],
    registry: &Registry,
    shares: &[(usize, G2)],
    threshold: Fr,
) -> Result<DTVRFAggProof, Error> {
    let inputs = prepare(crs, x, registry, &images(shares))?;
    prove(crs, registry, inputs, shares, threshold)
}

/// Combined Agg and AggProve after individual Verify. Reuse e(P, π_i)
/// in the two identical seed transcripts and compute avk only once.
pub fn try_aggregate(
    crs: &CRS,
    x: &[u8],
    registry: &Registry,
    evals: &[(usize, PartyEval)],
    threshold: Fr,
) -> Result<(GT, DTVRFAggProof), Error> {
    let shares: Vec<_> = evals.iter().map(|(i, ev)| (*i, ev.pi)).collect();
    let values = images(&shares);
    if !evals
        .iter()
        .zip(&values)
        .all(|((_, ev), (_, y))| ev.y == *y)
    {
        return Err(Error::InvalidMessage("partial image mismatch".into()));
    }
    let inputs = prepare(crs, x, registry, &values)?;
    let y = image(&inputs, &values);
    Ok((y, prove(crs, registry, inputs, &shares, threshold)?))
}

/// Convenience wrapper for benchmarks with pre-verified local evaluations.
pub fn aggregate(
    crs: &CRS,
    x: &[u8],
    registry: &Registry,
    evals: &[(usize, PartyEval)],
    threshold: Fr,
) -> (GT, DTVRFAggProof) {
    try_aggregate(crs, x, registry, evals, threshold).expect("valid DT-VRF aggregation inputs")
}
