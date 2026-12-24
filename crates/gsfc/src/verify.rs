use ark_ec::{CurveGroup, VariableBaseMSM};
use gsipa_core::bilinear::*;
use gsipa_core::crs::CRS;
use gsipa_core::message::{verify_msg_vector, MessageVector};

/// Public-function preprocessing, also the scalar commitment of Scheme 3.
/// Bases B̂_q, ..., B̂_1 correspond to b_1, ..., b_q.
pub fn prepare_b(crs: &CRS, b: &[Fr]) -> G2 {
    assert_eq!(b.len(), crs.q);
    let mut bases = G2::normalize_batch(&crs.g2_powers[..crs.q]);
    bases.reverse();
    G2::msm(&bases, b).expect("one coefficient per base")
}

/// Online Scheme 1 verification for a locally prepared, fixed public b.
/// The caller is responsible for using the matching output of `prepare_b`.
pub fn verify_prepared(crs: &CRS, com: &G1, pi_y: &G1, cb_hat: &G2, y: &G1) -> bool {
    let b_q1 = crs.g2_power(crs.q + 1).expect("missing B̂_{q+1}");
    pairing(com, cb_hat) == pairing(pi_y, &g2_generator()) * pairing(y, b_q1)
}

/// Full Scheme 1 verification. Computes the scalar commitment on every call.
pub fn verify(crs: &CRS, com: &G1, pi_y: &G1, b: &[Fr], y: &G1) -> bool {
    b.len() == crs.q && verify_prepared(crs, com, pi_y, &prepare_b(crs, b), y)
}

/// Definition 11 SPVC.Verify, with the same 0-based indexing as the opening API.
/// This entry point checks all supplied messages before checking position i.
/// Scheme 1's aggregate opening verifier needs no individual message vector.
pub fn verify_spvc_position(
    crs: &CRS,
    com: &G1,
    messages: &MessageVector,
    i: usize,
    pi_i: &G1,
) -> bool {
    if i >= crs.q || !verify_msg_vector(crs, messages) {
        return false;
    }
    let base = crs.g2_power(crs.q - i).unwrap();
    pairing(com, base) == pairing(pi_i, &g2_generator()) * pairing(&messages.messages[i].m1, base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commit::commit;
    use crate::open::{compute_spvc_open_single, open};
    use ark_ff::UniformRand;
    use gsipa_core::crs::CRS;
    use gsipa_core::message::{msg_gen_vector, verify_msg_vector};
    use rand::thread_rng;

    #[test]
    fn test_gsfc_full_roundtrip() {
        let mut rng = thread_rng();
        let q = 8;
        let (crs, _td) = CRS::generate(q, &mut rng);
        let msg_vec = msg_gen_vector(&crs, &mut rng);
        assert!(verify_msg_vector(&crs, &msg_vec));

        let com = commit(&crs, &msg_vec, &mut rng);
        let b: Vec<Fr> = (0..q).map(|_| Fr::rand(&mut rng)).collect();

        let (y, pi_y) = open(&crs, &com, &msg_vec, &b);
        assert!(
            verify(&crs, &com.com, &pi_y, &b, &y),
            "GSFC verification should pass for correct opening"
        );
    }

    #[test]
    fn test_gsfc_wrong_y_rejected() {
        let mut rng = thread_rng();
        let q = 8;
        let (crs, _td) = CRS::generate(q, &mut rng);
        let msg_vec = msg_gen_vector(&crs, &mut rng);
        let com = commit(&crs, &msg_vec, &mut rng);
        let b: Vec<Fr> = (0..q).map(|_| Fr::rand(&mut rng)).collect();

        let (y, pi_y) = open(&crs, &com, &msg_vec, &b);

        let fake_y = y * Fr::from(2u64);
        assert!(
            !verify(&crs, &com.com, &pi_y, &b, &fake_y),
            "Verification should reject tampered Y"
        );
    }

    #[test]
    fn test_gsfc_wrong_proof_rejected() {
        let mut rng = thread_rng();
        let q = 8;
        let (crs, _td) = CRS::generate(q, &mut rng);
        let msg_vec = msg_gen_vector(&crs, &mut rng);
        let com = commit(&crs, &msg_vec, &mut rng);

        let b: Vec<Fr> = (0..q).map(|_| Fr::rand(&mut rng)).collect();
        let (y, pi_y) = open(&crs, &com, &msg_vec, &b);

        let fake_pi = pi_y * Fr::from(3u64);
        assert!(
            !verify(&crs, &com.com, &fake_pi, &b, &y),
            "Verification should reject tampered proof"
        );
    }

    #[test]
    fn test_gsfc_function_binding() {
        let mut rng = thread_rng();
        let q = 8;
        let (crs, _td) = CRS::generate(q, &mut rng);
        let msg_vec = msg_gen_vector(&crs, &mut rng);
        let com = commit(&crs, &msg_vec, &mut rng);

        let b: Vec<Fr> = (0..q).map(|_| Fr::rand(&mut rng)).collect();
        let (y, pi_y) = open(&crs, &com, &msg_vec, &b);

        let fake_y = g1_generator() * Fr::rand(&mut rng);

        if y != fake_y {
            assert!(
                !verify(&crs, &com.com, &pi_y, &b, &fake_y),
                "Same proof should not verify for a different Y"
            );
        }
    }

    #[test]
    fn test_spvc_single_verification_q8() {
        let mut rng = thread_rng();
        let q = 8;
        let (crs, _td) = CRS::generate(q, &mut rng);
        let msg_vec = msg_gen_vector(&crs, &mut rng);
        let com = commit(&crs, &msg_vec, &mut rng);

        let p_hat = g2_generator();
        for i in 0..q {
            let pi_i = compute_spvc_open_single(&crs, &com, &msg_vec, i);
            let b_qi = crs.g2_power(q + 1 - (i + 1)).unwrap();

            let lhs = pairing(&com.com, b_qi);
            let rhs = pairing(&pi_i, &p_hat) * pairing(&msg_vec.messages[i].m1, b_qi);

            assert_eq!(lhs, rhs, "SPVC failed at position {}", i);
        }
    }

    #[test]
    fn test_spvc_q2_full_roundtrip() {
        let mut rng = thread_rng();
        let q = 2;
        let (crs, _td) = CRS::generate(q, &mut rng);
        let msg_vec = msg_gen_vector(&crs, &mut rng);
        let com = commit(&crs, &msg_vec, &mut rng);

        let b: Vec<Fr> = (0..q).map(|_| Fr::rand(&mut rng)).collect();
        for i in 0..q {
            let pi_i = compute_spvc_open_single(&crs, &com, &msg_vec, i);
            assert!(verify_spvc_position(&crs, &com.com, &msg_vec, i, &pi_i));
        }
        let (y, pi_y) = open(&crs, &com, &msg_vec, &b);
        assert!(
            verify(&crs, &com.com, &pi_y, &b, &y),
            "GSFC verify should pass with q=2"
        );
    }
}
