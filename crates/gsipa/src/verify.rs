use crate::prove::{GSIPAProof, Statement};
use gsipa_core::bilinear::*;
use gsipa_core::crs::CRS;

/// Both equations of Scheme 3. Setup stores the sum of the first q G1 bases.
pub fn verify(crs: &CRS, com_a: &G1, cb_hat: &G2, y: &G1, proof: &GSIPAProof) -> bool {
    gsfc::verify_prepared(crs, com_a, &proof.pi_y, cb_hat, y)
        && pairing(&crs.sum_g1_first_q, cb_hat) == pairing(&crs.g1_base, &proof.pi_hat)
}

pub fn verify_statement(crs: &CRS, x: &Statement, proof: &GSIPAProof) -> bool {
    verify(crs, &x.com_a, &x.cb_hat, &x.y, proof)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prove::prove;
    use ark_ff::UniformRand;
    use gsipa_core::crs::CRS;
    use gsipa_core::message::{msg_gen_vector, verify_msg_vector, MessageVector};
    use rand::thread_rng;

    fn setup_gsipa(q: usize) -> (CRS, G1, MessageVector, Vec<Fr>, Fr) {
        let mut rng = thread_rng();
        let (crs, _td) = CRS::generate(q, &mut rng);
        let msg_vec = msg_gen_vector(&crs, &mut rng);
        assert!(verify_msg_vector(&crs, &msg_vec));

        // Compute C_A
        let r = Fr::rand(&mut rng);
        let p = crs.g1_base;
        let mut ca = p * r;
        for msg in &msg_vec.messages {
            ca += msg.m1;
        }

        let b: Vec<Fr> = (0..q).map(|_| Fr::rand(&mut rng)).collect();
        (crs, ca, msg_vec, b, r)
    }

    #[test]
    fn test_gsipa_full_roundtrip() {
        let q = 8;
        let (crs, ca, msg_vec, b, r) = setup_gsipa(q);

        let (proof, _ca, cb_hat) = prove(&crs, &msg_vec, &b, &r, &ca);

        // Compute Y = ∏ M_{i0}^{b_i}
        let mut y = G1::default();
        for (i, msg) in msg_vec.messages.iter().enumerate() {
            y += msg.m0 * b[i];
        }

        assert!(
            verify(&crs, &ca, &cb_hat, &y, &proof),
            "GSIPA verification should pass"
        );
    }

    #[test]
    fn test_gsipa_wrong_y_rejected() {
        let q = 8;
        let (crs, ca, msg_vec, b, r) = setup_gsipa(q);
        let (proof, _ca, cb_hat) = prove(&crs, &msg_vec, &b, &r, &ca);

        // Wrong Y
        let fake_y = g1_generator() * Fr::rand(&mut thread_rng());
        assert!(
            !verify(&crs, &ca, &cb_hat, &fake_y, &proof),
            "GSIPA should reject wrong Y"
        );
    }

    #[test]
    fn test_gsipa_bad_proof_rejected() {
        let q = 8;
        let (crs, ca, msg_vec, b, r) = setup_gsipa(q);
        let (mut proof, _ca, cb_hat) = prove(&crs, &msg_vec, &b, &r, &ca);

        // Tamper with π_y
        proof.pi_y *= Fr::from(2u64);

        let mut y = G1::default();
        for (i, msg) in msg_vec.messages.iter().enumerate() {
            y += msg.m0 * b[i];
        }

        assert!(
            !verify(&crs, &ca, &cb_hat, &y, &proof),
            "GSIPA should reject tampered proof"
        );
    }

    #[test]
    fn scheme_3_matches_literal_products_and_roundtrips() {
        use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
        use gsipa_core::message::msg_gen;
        use rand::{rngs::StdRng, SeedableRng};

        fn roundtrip<T: CanonicalSerialize + CanonicalDeserialize>(value: &T, size: usize) -> T {
            let mut bytes = vec![];
            value.serialize_compressed(&mut bytes).unwrap();
            assert_eq!(bytes.len(), size);
            let mut remaining = bytes.as_slice();
            let decoded = T::deserialize_compressed(&mut remaining).unwrap();
            assert!(remaining.is_empty());
            decoded
        }

        let mut rng = StdRng::seed_from_u64(234);
        // Exercise the one-component case, odd sizes, and powers of two.
        for q in [1, 2, 5, 8] {
            let base = g1_generator() * Fr::from(17u64);
            let (crs, _) = CRS::generate_with_base(q, base, &mut rng);
            let (messages, secrets): (Vec<_>, Vec<_>) =
                (1..=q).map(|i| msg_gen(&crs, i, &mut rng)).unzip();
            let msg_vec = MessageVector { messages };
            let state = gsfc::commit_checked(&crs, &msg_vec, &mut rng).unwrap();
            let b: Vec<_> = (0..q).map(|_| Fr::rand(&mut rng)).collect();
            let (proof, com_a, cb_hat) = prove(&crs, &msg_vec, &b, &state.r, &state.com);

            // Evaluate the formulas directly, using known input scalars rather
            // than the prover's tag lookup, sliding windows, and MSM.
            let mut expected_ca = crs.g1_base * state.r;
            let mut expected_cb = G2::default();
            let mut expected_hat = G2::default();
            let mut expected_opening = G1::default();
            let mut dot = Fr::default();
            for i in 1..=q {
                let bi = b[i - 1];
                expected_ca += *crs.g1_power(i).unwrap() * secrets[i - 1];
                expected_cb += *crs.g2_power(q + 1 - i).unwrap() * bi;
                dot += secrets[i - 1] * bi;
                let mut opening = *crs.g1_power(q + 1 - i).unwrap() * state.r;
                for j in 1..=q {
                    let power = q + 1 - i + j;
                    expected_hat += *crs.g2_power(power).unwrap() * bi;
                    if j != i {
                        opening += *crs.g1_power(power).unwrap() * secrets[j - 1];
                    }
                }
                assert_eq!(
                    gsfc::compute_spvc_open_single(&crs, &state, &msg_vec, i - 1),
                    opening
                );
                expected_opening += opening * bi;
            }
            let y = crs.g1_base * dot;
            assert_eq!(com_a, expected_ca);
            assert_eq!(cb_hat, expected_cb);
            assert_eq!(proof.pi_y, expected_opening);
            assert_eq!(proof.pi_hat, expected_hat);
            assert_eq!(
                gsfc::open(&crs, &state, &msg_vec, &b),
                (y, expected_opening)
            );
            assert!(gsfc::verify_prepared(
                &crs,
                &com_a,
                &proof.pi_y,
                &cb_hat,
                &y
            ));
            assert!(gsfc::verify(&crs, &com_a, &proof.pi_y, &b, &y));

            let x = Statement { y, com_a, cb_hat };
            let received_x = roundtrip(&x, 192);
            let received_proof = roundtrip(&proof, 144);
            assert_eq!(received_x, x);
            assert_eq!(received_proof, proof);
            assert!(verify_statement(&crs, &received_x, &received_proof));
        }
    }
}
