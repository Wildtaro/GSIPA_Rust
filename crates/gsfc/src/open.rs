use crate::commit::Commitment;
use ark_ec::{CurveGroup, VariableBaseMSM};
use gsipa_core::bilinear::*;
use gsipa_core::crs::CRS;
use gsipa_core::message::{tag_index, MessageVector};

/// Definition 11 uses 1-based positions. This API uses a 0-based index i.
/// With zero-based i,j the tag's second index is still q+1-i+j.
pub fn compute_spvc_open_single_with_r(crs: &CRS, msg_vec: &MessageVector, i: usize, r: &Fr) -> G1 {
    let q = crs.q;
    assert_eq!(msg_vec.messages.len(), q);
    assert!(i < q);
    let mut pi = *crs.g1_power(q - i).expect("missing opening base") * *r;
    for (j, msg) in msg_vec.messages.iter().enumerate() {
        if i != j {
            let offset = tag_index(j + 1, q + 1 - i + j, q).expect("missing tag");
            pi += msg.tags[offset];
        }
    }
    pi
}

pub fn compute_spvc_open_single(
    crs: &CRS,
    commitment: &Commitment,
    msg_vec: &MessageVector,
    i: usize,
) -> G1 {
    compute_spvc_open_single_with_r(crs, msg_vec, i, &commitment.r)
}

/// Evaluate Y independently of the proof. Scheme 3 takes Y in its statement.
pub fn evaluate(msg_vec: &MessageVector, b: &[Fr]) -> G1 {
    let points: Vec<_> = msg_vec.messages.iter().map(|m| m.m0).collect();
    G1::msm(&G1::normalize_batch(&points), b).expect("one coefficient per message")
}

/// Common batched opening used by Scheme 1 and Scheme 3.
/// Read the structured tags in place, preserving each SPVC.Open computation.
pub fn aggregate_openings(crs: &CRS, msg_vec: &MessageVector, b: &[Fr], r: &Fr) -> G1 {
    assert_eq!(b.len(), crs.q);
    assert_eq!(msg_vec.messages.len(), crs.q);
    let openings: Vec<_> = (0..crs.q)
        .map(|i| compute_spvc_open_single_with_r(crs, msg_vec, i, r))
        .collect();
    G1::msm(&G1::normalize_batch(&openings), b).expect("one coefficient per opening")
}

/// Scheme 1 opening, returning the value Y and witness π_y.
pub fn open(crs: &CRS, commitment: &Commitment, msg_vec: &MessageVector, b: &[Fr]) -> (G1, G1) {
    assert_eq!(b.len(), crs.q);
    (
        evaluate(msg_vec, b),
        aggregate_openings(crs, msg_vec, b, &commitment.r),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commit::commit;
    use ark_ff::UniformRand;
    use gsipa_core::crs::CRS;
    use gsipa_core::message::{msg_gen_vector, verify_msg_vector};
    use rand::thread_rng;

    #[test]
    fn test_open_roundtrip_small() {
        let mut rng = thread_rng();
        let q = 8;
        let (crs, _td) = CRS::generate(q, &mut rng);
        let msg_vec = msg_gen_vector(&crs, &mut rng);
        assert!(verify_msg_vector(&crs, &msg_vec));

        let com = commit(&crs, &msg_vec, &mut rng);

        // Random b vector
        let b: Vec<Fr> = (0..q).map(|_| Fr::rand(&mut rng)).collect();

        let (y, pi_y) = open(&crs, &com, &msg_vec, &b);

        // y and pi_y should be non-identity (with high probability)
        assert_ne!(y, G1::default());
        assert_ne!(pi_y, G1::default());
    }

    #[test]
    fn test_open_deterministic() {
        let mut rng = thread_rng();
        let q = 5;
        let (crs, _td) = CRS::generate(q, &mut rng);
        let msg_vec = msg_gen_vector(&crs, &mut rng);
        let com = commit(&crs, &msg_vec, &mut rng);

        // All-ones b vector
        let b: Vec<Fr> = (0..q).map(|_| Fr::from(1u64)).collect();
        let (y, _pi_y) = open(&crs, &com, &msg_vec, &b);

        // Y should equal ∏ M_{i0} when b = (1,1,...,1)
        let mut expected_y = G1::default();
        for msg in &msg_vec.messages {
            expected_y += msg.m0;
        }
        assert_eq!(y, expected_y);
    }
}
