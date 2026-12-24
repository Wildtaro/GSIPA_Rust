use ark_ff::{UniformRand, Zero};
use gsipa_core::bilinear::*;
use gsipa_core::crs::CRS;
use gsipa_core::message::{verify_msg_vector, MessageVector};
use rand::Rng;

/// Local state for Scheme 1. Only `com` is the public commitment.
/// Keep `r` and the original messages with the committer for openings.
#[derive(Clone)]
pub struct Commitment {
    pub com: G1,
    pub r: Fr,
}

/// Definition 11. Validate externally supplied messages before committing.
pub fn commit_checked<R: Rng>(
    crs: &CRS,
    msg_vec: &MessageVector,
    rng: &mut R,
) -> Option<Commitment> {
    if !verify_msg_vector(crs, msg_vec) {
        return None;
    }
    Some(commit(crs, msg_vec, rng))
}

/// Scheme 1 commitment for locally generated or already validated messages.
/// Section 6 measures this step after message generation.
pub fn commit<R: Rng>(crs: &CRS, msg_vec: &MessageVector, rng: &mut R) -> Commitment {
    assert_eq!(msg_vec.messages.len(), crs.q);
    let mut r = Fr::rand(rng);
    while r.is_zero() {
        r = Fr::rand(rng);
    }
    let mut com = crs.g1_base * r;
    for msg in &msg_vec.messages {
        com += msg.m1;
    }
    Commitment { com, r }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
    use gsipa_core::message::msg_gen_vector;
    use rand::{rngs::StdRng, SeedableRng};

    #[test]
    fn commit_checked_roundtrip() {
        let mut rng = StdRng::seed_from_u64(1);
        let (crs, _) = CRS::generate(4, &mut rng);
        let msg_vec = msg_gen_vector(&crs, &mut rng);
        let state = commit_checked(&crs, &msg_vec, &mut rng).unwrap();
        assert!(!state.r.is_zero());
        let mut bytes = vec![];
        state.com.serialize_compressed(&mut bytes).unwrap();
        assert_eq!(bytes.len(), 48);
        assert_eq!(G1::deserialize_compressed(&bytes[..]).unwrap(), state.com);
    }
}
