use crate::scalar_ipa::commit_scalar;
use ark_ff::{UniformRand, Zero};
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use gsipa_core::{
    msg_gen_with_secret, verify_msg_vector, Error, Fr, Message, MessageVector, CRS, G1,
};
use rand::Rng;

/// KeyGen. The public key contains vk_i = S^{k_i} in m0 and its structured tags.
/// The private scalar stays with the participant.
pub fn keygen<R: Rng>(crs: &CRS, i: usize, rng: &mut R) -> (Message, Fr) {
    let mut sk = Fr::rand(rng);
    while sk.is_zero() {
        sk = Fr::rand(rng);
    }
    (msg_gen_with_secret(crs, i, sk), sk)
}

pub fn keygen_all<R: Rng>(crs: &CRS, rng: &mut R) -> (MessageVector, Vec<Fr>) {
    let (messages, secrets) = (1..=crs.q).map(|i| keygen(crs, i, rng)).unzip();
    (MessageVector { messages }, secrets)
}

/// Public commitments fixed before evaluation, shared across all thresholds.
#[derive(Clone, Debug, CanonicalSerialize, CanonicalDeserialize)]
pub struct RegistryKey {
    pub com_vk: G1,
    pub com_w: G1,
}

/// Registration data retained by the aggregator. No individual private keys.
pub struct Registry {
    pub messages: MessageVector,
    pub vk: RegistryKey,
    pub(crate) weights: Vec<Fr>,
    pub(crate) randomizer: Fr,
}

/// Precompute the commitments of locally generated or previously validated
/// public keys and weights. This step is independent of x and of the threshold.
pub fn prepare_registry<R: Rng>(
    crs: &CRS,
    messages: MessageVector,
    weights: Vec<Fr>,
    rng: &mut R,
) -> Registry {
    assert_eq!(messages.messages.len(), crs.q);
    assert!(messages
        .messages
        .iter()
        .all(|msg| msg.tags.len() == crs.q - 1));
    assert_eq!(weights.len(), crs.q);
    let commitment = gsfc::commit(crs, &messages, rng);
    Registry {
        vk: RegistryKey {
            com_vk: commitment.com,
            com_w: commit_scalar(crs, &weights),
        },
        randomizer: commitment.r,
        messages,
        weights,
    }
}

/// Registration path for externally supplied keys. Validate all structured
/// messages once, before the registry is used for any evaluations.
pub fn register_checked<R: Rng>(
    crs: &CRS,
    messages: MessageVector,
    weights: Vec<Fr>,
    rng: &mut R,
) -> Result<Registry, Error> {
    if weights.len() != crs.q || !verify_msg_vector(crs, &messages) {
        return Err(Error::InvalidMessage("invalid DT-VRF registry".into()));
    }
    Ok(prepare_registry(crs, messages, weights, rng))
}
