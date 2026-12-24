use ark_ff::{Field, One, PrimeField, Zero};
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use dtvrf::{
    agg, agg_prove, agg_verify, aggregate, derive_challenge, eval, hash_to_g2, keygen_all,
    prepare_registry, register_checked, setup, try_aggregate, verify_eval, DTVRFAggProof,
    PartyEval, RegistryKey,
};
use gsipa_core::{g1_generator, pairing, Fr, GT};
use rand::{rngs::StdRng, SeedableRng};

fn encode<P: CanonicalSerialize>(value: &P) -> Vec<u8> {
    let mut bytes = Vec::new();
    value.serialize_compressed(&mut bytes).unwrap();
    bytes
}

fn received<P: CanonicalSerialize + CanonicalDeserialize>(value: &P, expected_bytes: usize) -> P {
    let bytes = encode(value);
    assert_eq!(bytes.len(), expected_bytes);
    let mut input = bytes.as_slice();
    let decoded = P::deserialize_compressed(&mut input).unwrap();
    assert!(input.is_empty());
    decoded
}

#[test]
fn aggregation_agrees_with_separate_algorithms_and_direct_evaluation() {
    let mut rng = StdRng::seed_from_u64(415);
    let x = b"epoch 0415";
    for (q, subset) in [(1, vec![1]), (5, vec![4, 1, 5]), (8, vec![8, 3, 1, 4, 6])] {
        let params = setup(q, &mut rng);
        let crs = &params.crs;
        assert_ne!(crs.g1_base, g1_generator());
        let (keys, sks) = keygen_all(crs, &mut rng);
        let registry = register_checked(crs, keys, vec![Fr::one(); q], &mut rng).unwrap();
        let vk: RegistryKey = received(&registry.vk, 96);
        let t = Fr::from(subset.len() as u64);
        let evals: Vec<_> = subset
            .iter()
            .map(|&i| {
                let pk = registry.messages.messages[i - 1].m0;
                assert_eq!(pk, crs.g1_base * sks[i - 1]);
                let ev: PartyEval = received(&eval(&sks[i - 1], x), 576 + 96);
                assert!(verify_eval(crs, &pk, x, &ev.y, &ev.pi));
                assert_eq!(
                    ev.y,
                    pairing(&g1_generator(), &hash_to_g2(x)).pow(sks[i - 1].into_bigint())
                );
                (i, ev)
            })
            .collect();

        let (image, proof) = aggregate(crs, x, &registry, &evals, t);
        let y: GT = received(&image, 576);
        let pi: DTVRFAggProof = received(&proof, 48 + 96 + 32 + 2 * 96 + 32 + 4 * 144);
        assert!(agg_verify(crs, &vk, x, t, &y, &pi));

        let outputs: Vec<_> = evals.iter().map(|(i, ev)| (*i, ev.y)).collect();
        let shares: Vec<_> = evals.iter().map(|(i, ev)| (*i, ev.pi)).collect();
        assert_eq!(agg(crs, x, &registry, &outputs).unwrap(), (pi.avk, y));
        let standalone = agg_prove(crs, x, &registry, &shares, t).unwrap();
        assert_eq!(encode(&standalone), encode(&proof));

        // A reference calculation using only the participant keys in this test.
        let r = derive_challenge(&pi.r_seed, q);
        let exponent = subset
            .iter()
            .fold(Fr::zero(), |sum, &i| sum + sks[i - 1] * r[i - 1]);
        assert_eq!(pi.avk, crs.g1_base * exponent);
        assert_eq!(pi.pi_prime, hash_to_g2(x) * exponent);
        assert_eq!(y, pairing(&g1_generator(), &pi.pi_prime));
    }
}

#[test]
fn dynamic_and_weighted_thresholds_reuse_the_directory() {
    let mut rng = StdRng::seed_from_u64(416);
    let crs = setup(4, &mut rng).crs;
    let (messages, sks) = keygen_all(&crs, &mut rng);
    let weights = [1u64, 7, 2, 3].map(Fr::from).to_vec();
    let registry = prepare_registry(&crs, messages, weights, &mut rng);
    for (x, indices, total) in [
        (b"epoch1", vec![3], 2u64),
        (b"epoch2", vec![4, 2], 10),
        (b"epoch3", vec![1, 2, 3, 4], 13),
    ] {
        let evals: Vec<_> = indices.iter().map(|&i| (i, eval(&sks[i - 1], x))).collect();
        let t = Fr::from(total);
        let (y, proof) = try_aggregate(&crs, x, &registry, &evals, t).unwrap();
        assert!(agg_verify(&crs, &registry.vk, x, t, &y, &proof));
        assert!(!agg_verify(
            &crs,
            &registry.vk,
            x,
            t + Fr::one(),
            &y,
            &proof
        ));
        assert!(!agg_verify(&crs, &registry.vk, b"other", t, &y, &proof));
    }
}

#[test]
fn participating_indices_are_one_based_and_distinct() {
    let mut rng = StdRng::seed_from_u64(417);
    let crs = setup(3, &mut rng).crs;
    let (messages, sks) = keygen_all(&crs, &mut rng);
    let registry = prepare_registry(&crs, messages, vec![Fr::one(); 3], &mut rng);
    let x = b"sample";
    let ev = eval(&sks[0], x);
    assert!(!verify_eval(
        &crs,
        &registry.messages.messages[0].m0,
        b"other",
        &ev.y,
        &ev.pi
    ));
    assert!(agg(&crs, x, &registry, &[]).is_err());
    assert!(agg(&crs, x, &registry, &[(0, ev.y)]).is_err());
    assert!(agg(&crs, x, &registry, &[(4, ev.y)]).is_err());
    assert!(agg(&crs, x, &registry, &[(1, ev.y), (1, ev.y)]).is_err());
}
