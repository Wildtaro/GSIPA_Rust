use crate::bilinear::*;
use crate::crs::CRS;
use ark_ff::UniformRand;
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use rand::Rng;

/// A single SPVC message at index i (1-indexed).
///
/// Structure (from paper Eq. 1):
/// - M_{i0} = P^{m_i}
/// - M_{i1} = B_i^{m_i} = P^{α^i · m_i}
/// - T_{ij} = B_j^{m_i} = P^{α^j · m_i} for j ∈ [i+1, i+q] \ {q+1}
#[derive(Clone, Debug, PartialEq, Eq, CanonicalSerialize, CanonicalDeserialize)]
pub struct Message {
    /// M_{i0} = P^{m_i} — the main message (public key).
    pub m0: G1,
    /// M_{i1} = B_i^{m_i} = P^{α^i · m_i}.
    pub m1: G1,
    /// Tags: T_{ij} for j ∈ [i+1, i+q] \ {q+1}.
    /// These are stored sequentially in order of increasing j,
    /// skipping the hole at j = q+1.
    pub tags: Vec<G1>,
}

/// A vector of q SPVC messages.
#[derive(Clone, Debug, PartialEq, Eq, CanonicalSerialize, CanonicalDeserialize)]
pub struct MessageVector {
    pub messages: Vec<Message>,
}

/// Compute the 0-indexed offset into the tags vector for T_{i, j}.
///
/// For message at 1-indexed position `i`, its tags cover:
///   j ∈ [i+1, i+q] \ {q+1}
/// `target` is the 1-indexed second index of T_{i, target}.
///
/// Returns the offset into `tags` if the target is valid, or None.
pub fn tag_index(i: usize, target: usize, q: usize) -> Option<usize> {
    if i == 0 || i > q || q > usize::MAX / 2 {
        return None;
    }
    let hole = q + 1;
    let start = i + 1;
    let end = i + q;

    // target must be in [i+1, i+q] and not be the hole
    if target < start || target > end || target == hole {
        return None;
    }

    // Count how many valid positions come before `target`.
    // We count all positions in [start, target-1], excluding the hole.
    let mut offset = target - start;
    if hole >= start && hole < target {
        offset -= 1; // the hole occupies one of the counted positions
    }
    Some(offset)
}

/// Generate a single SPVC message for position i (1-indexed).
///
/// Returns (Message, secret_m_i). The Message is public;
/// the secret is kept by the party.
pub fn msg_gen<R: Rng>(crs: &CRS, i: usize, rng: &mut R) -> (Message, Fr) {
    let secret = Fr::rand(rng);
    (msg_gen_with_secret(crs, i, secret), secret)
}

/// Produce only the public message of Eq. (1). The scalar remains with its issuer.
pub fn msg_gen_with_secret(crs: &CRS, i: usize, secret: Fr) -> Message {
    let q = crs.q;
    assert!((1..=q).contains(&i), "message index outside 1..=q");
    let m0 = crs.g1_base * secret;
    let m1 = *crs.g1_power(i).unwrap() * secret;
    let tags = ((i + 1)..=(i + q))
        .filter(|&j| j != q + 1)
        .map(|j| *crs.g1_power(j).unwrap() * secret)
        .collect();
    Message { m0, m1, tags }
}

/// Verify that a single message is well-formed with respect to the CRS.
///
/// Checks (from paper, Definition 11 — VerifyMsg):
/// 1. e(M_{i1}, B̂_{j-i}) == e(T_{ij}, P̂)  for each stored tag T_{ij}
/// 2. e(M_{i1}, P̂) == e(M_{i0}, B̂_i)
pub fn verify_msg(crs: &CRS, msg: &Message, i: usize) -> bool {
    let q = crs.q;
    if !(1..=q).contains(&i) || msg.tags.len() != q - 1 {
        return false;
    }
    let p_hat = g2_generator();
    if pairing(&msg.m1, &p_hat) != pairing(&msg.m0, crs.g2_power(i).unwrap()) {
        return false;
    }
    ((i + 1)..=(i + q))
        .filter(|&j| j != q + 1)
        .zip(&msg.tags)
        .all(|(j, tag)| pairing(&msg.m1, crs.g2_power(j - i).unwrap()) == pairing(tag, &p_hat))
}

/// Generate a full message vector of length q.
pub fn msg_gen_vector<R: Rng>(crs: &CRS, rng: &mut R) -> MessageVector {
    let mut messages = Vec::with_capacity(crs.q);
    for i in 1..=crs.q {
        let (msg, _sk) = msg_gen(crs, i, rng);
        messages.push(msg);
    }
    MessageVector { messages }
}

/// Verify all messages in a vector.
pub fn verify_msg_vector(crs: &CRS, msg_vec: &MessageVector) -> bool {
    if msg_vec.messages.len() != crs.q {
        return false;
    }
    for (i, msg) in msg_vec.messages.iter().enumerate() {
        if !verify_msg(crs, msg, i + 1) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crs::CRS;
    use rand::thread_rng;

    #[test]
    fn test_tag_index_small() {
        // q=5, message at i=1: tags for j ∈ [2, 6] \ {6} = {2,3,4,5}
        // At offset 0: T_{1,2}, offset 1: T_{1,3}, offset 2: T_{1,4}, offset 3: T_{1,5}
        assert_eq!(tag_index(1, 2, 5), Some(0));
        assert_eq!(tag_index(1, 3, 5), Some(1));
        assert_eq!(tag_index(1, 4, 5), Some(2));
        assert_eq!(tag_index(1, 5, 5), Some(3));
        assert_eq!(tag_index(1, 6, 5), None); // hole!
        assert_eq!(tag_index(1, 7, 5), None); // beyond range

        // q=5, message at i=3: tags for j ∈ [4, 8] \ {6} = {4,5,7,8}
        assert_eq!(tag_index(3, 4, 5), Some(0));
        assert_eq!(tag_index(3, 5, 5), Some(1));
        assert_eq!(tag_index(3, 6, 5), None); // hole!
        assert_eq!(tag_index(3, 7, 5), Some(2)); // skipped hole → offset 2
        assert_eq!(tag_index(3, 8, 5), Some(3));

        // q=8, message at i=8 (j=8): tags for j ∈ [9, 16] \ {9} = {10,11,12,13,14,15,16}
        // Hole at start (q+1=9 equals start=9): offset 0→pos10, offset 6→pos16
        assert_eq!(tag_index(8, 9, 8), None); // hole!
        assert_eq!(tag_index(8, 10, 8), Some(0));
        assert_eq!(tag_index(8, 16, 8), Some(6));
    }

    #[test]
    fn test_msg_gen_and_verify() {
        let mut rng = thread_rng();
        let q = 10;
        let (crs, _td) = CRS::generate(q, &mut rng);

        for i in 1..=q {
            let (msg, _sk) = msg_gen(&crs, i, &mut rng);
            assert!(
                verify_msg(&crs, &msg, i),
                "Message {} failed verification",
                i
            );
        }
    }

    #[test]
    fn test_msg_gen_vector() {
        let mut rng = thread_rng();
        let q = 8;
        let (crs, _td) = CRS::generate(q, &mut rng);

        let msg_vec = msg_gen_vector(&crs, &mut rng);
        assert_eq!(msg_vec.messages.len(), q);
        assert!(verify_msg_vector(&crs, &msg_vec));
    }

    #[test]
    fn test_bad_message_rejected() {
        let mut rng = thread_rng();
        let q = 8;
        let (crs, _td) = CRS::generate(q, &mut rng);

        let (mut msg, _sk) = msg_gen(&crs, 1, &mut rng);

        // Tamper with m0
        msg.m0 = g1_generator() * Fr::from(12345u64);
        assert!(
            !verify_msg(&crs, &msg, 1),
            "Tampered message should be rejected"
        );
    }

    #[test]
    fn eq1_explicit_powers_and_public_encoding() {
        for q in [1, 3, 8] {
            let alpha = Fr::from(5u64);
            let (crs, tk) = CRS::generate_with_alpha(q, alpha);
            let explicit = |j: usize| (0..j).fold(Fr::from(1u64), |x, _| x * alpha);
            assert_eq!(tk.b_q1_g1, g1_generator() * explicit(q + 1));
            for i in 1..=q {
                let x = Fr::from((10 + i) as u64);
                let msg = msg_gen_with_secret(&crs, i, x);
                assert_eq!(msg.m0, g1_generator() * x);
                assert_eq!(msg.m1, g1_generator() * (explicit(i) * x));
                assert_eq!(msg.tags.len(), q - 1);
                for j in i + 1..=i + q {
                    if j == q + 1 {
                        continue;
                    }
                    assert_eq!(
                        msg.tags[tag_index(i, j, q).unwrap()],
                        g1_generator() * (explicit(j) * x)
                    );
                }
                let mut bytes = Vec::new();
                msg.serialize_compressed(&mut bytes).unwrap();
                assert_eq!(bytes.len(), 48 * (q + 1) + 8);
                assert_eq!(Message::deserialize_compressed(&bytes[..]).unwrap(), msg);
                assert!(verify_msg(&crs, &msg, i));
            }
        }
    }
}
