use crate::{
    aggregate::{derive_challenge, DTVRFAggProof},
    eval::verify_eval,
    hpa::verify_hadamard,
    keygen::RegistryKey,
    scalar_ipa::verify_scalar_ipa,
};
use ark_ff::One;
use gsipa_core::{Fr, CRS, GT};

/// Scheme 4 AggVerify. avk is the first field of the received tuple.
/// The caller provides the threshold and previously registered commitments.
pub fn agg_verify(
    crs: &CRS,
    vk: &RegistryKey,
    x: &[u8],
    threshold: Fr,
    y: &GT,
    proof: &DTVRFAggProof,
) -> bool {
    if y.is_one() || !verify_eval(crs, &proof.avk, x, y, &proof.pi_prime) {
        return false;
    }
    if !gsipa::verify(
        crs,
        &vk.com_vk,
        &proof.com_u,
        &proof.avk,
        &proof.gsipa_proof,
    ) || !verify_scalar_ipa(
        crs,
        &vk.com_w,
        &proof.com_b,
        &threshold,
        &proof.threshold_proof,
    ) {
        return false;
    }
    let r = derive_challenge(&proof.r_seed, crs.q);
    verify_hadamard(
        crs,
        &proof.com_u,
        &proof.com_b,
        &r,
        &proof.hpa1,
        &proof.hpa2,
        &proof.z_hpa,
    )
}
