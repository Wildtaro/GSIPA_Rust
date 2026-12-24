use ark_bls12_381::g2;
use ark_ec::hashing::{
    curve_maps::wb::WBMap, map_to_curve_hasher::MapToCurveBasedHasher, HashToCurve,
};
use ark_ff::field_hashers::DefaultFieldHasher;
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use gsipa_core::{g1_generator, pairing, Fr, CRS, G1, G2, GT};
use sha2::Sha256;

/// Local instantiation of Scheme 4's H: byte strings to G2.
pub fn hash_to_g2(x: &[u8]) -> G2 {
    type H = MapToCurveBasedHasher<G2, DefaultFieldHasher<Sha256, 128>, WBMap<g2::Config>>;
    H::new(b"DT-VRF-V1-H-BLS12381G2_XMD:SHA-256_SSWU_RO_")
        .expect("BLS12-381 WB map")
        .hash(x)
        .expect("map input to G2")
        .into()
}

#[derive(Clone, Debug, CanonicalSerialize, CanonicalDeserialize)]
pub struct PartyEval {
    pub y: GT,
    pub pi: G2,
}

/// Combined Eval + Prove. The output uses P and the public key uses S.
pub fn eval(sk: &Fr, x: &[u8]) -> PartyEval {
    let pi = hash_to_g2(x) * sk;
    PartyEval {
        y: pairing(&g1_generator(), &pi),
        pi,
    }
}

/// Scheme 4: y = e(P, π) and e(vk, H(x)) = e(S, π).
pub fn verify_eval(crs: &CRS, vk: &G1, x: &[u8], y: &GT, pi: &G2) -> bool {
    pairing(&g1_generator(), pi) == *y && pairing(vk, &hash_to_g2(x)) == pairing(&crs.g1_base, pi)
}
