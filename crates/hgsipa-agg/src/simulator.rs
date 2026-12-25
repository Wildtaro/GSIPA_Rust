//! Appendix A.7, Eq. (60)–(61). Local test fixtures use true public outputs.
use super::*;
use hgsipa_core::{
    crs::CRS,
    message::generate_rows,
    wire::{decode, encode},
};
use rand::{rngs::StdRng, SeedableRng};

#[test]
fn honest_aggregate_and_appendix_roundtrips() {
    let mut rng = StdRng::seed_from_u64(20261225);
    for (n, q, l) in [
        (2, 1, 1),
        (2, 2, 2),
        (3, 1, 2),
        (3, 3, 3),
        (8, 4, 4),
        (8, 8, 2),
    ] {
        let (crs, td) = CRS::generate_for_simulation(n, &mut rng).unwrap();
        let (rows, scalars) = generate_rows(&crs, q, l, Mode::Standard, &mut rng).unwrap();
        let a = Prepared::new(&crs, &rows, Mode::Standard).unwrap();
        let b: Vec<_> = (0..q).map(|_| Fr::rand(&mut rng)).collect();
        let g = g1_generator();
        let outs: Vec<_> = scalars
            .iter()
            .map(|s| g * s.iter().zip(&b).map(|(x, y)| *x * y).sum::<Fr>())
            .collect();
        let proof = prove(&a, &outs, &b, &mut rng).unwrap();
        let bytes = encode(&proof);
        assert_eq!(bytes.len(), 368);
        let copy = decode::<AggProof>(&bytes).unwrap();
        assert_eq!(proof, copy);
        let start = pairing_count();
        assert!(verify(&a, &outs, &copy));
        assert_eq!(pairing_count() - start, 4);
        assert!(!verify(&a, &outs[1..], &copy));
        assert!(matches!(
            prove(&a, &outs, &b[1..], &mut rng),
            Err(Error::DimensionMismatch { .. })
        ));
        let c = &proof.0.commitment;
        let e = Evaluation::new(&a, &outs, &c.cb_hat, &c.pi_hi_hat).unwrap();
        assert_eq!(e.weights[0], Fr::ONE);
        assert_eq!(
            e.ca,
            rows.iter()
                .zip(&e.weights)
                .map(|(r, x)| r.ca * x)
                .sum::<G1>()
        );
        assert_eq!(
            e.ck,
            outs.iter().zip(&e.weights).map(|(v, x)| *v * x).sum::<G1>()
        );
        for domain in [b"H_A".as_slice(), b"H_agg".as_slice()] {
            let mut reference = b"HGSIPA/v1".to_vec();
            reference.push(domain.len() as u8);
            reference.extend(domain);
            reference.extend(crs.id());
            reference.extend(e.z);
            reference.extend((l as u64).to_le_bytes());
            for x in &e.weights {
                reference.extend(encode(x));
            }
            reference.extend(encode(&c.cb_hat));
            reference.extend(encode(&c.pi_hi_hat));
            reference.extend(encode(&c.ca));
            assert_eq!(e.prefix(domain, &a, c).into_bytes(), reference);
        }
        let (t, u, s) = (Fr::rand(&mut rng), Fr::rand(&mut rng), Fr::rand(&mut rng));
        let cb_hat = g2_generator() * t;
        let pi_hi_hat = *crs.g2_power(n).unwrap() * t;
        let e = Evaluation::new(&a, &outs, &cb_hat, &pi_hi_hat).unwrap();
        let carrier = Commitment {
            ca: e.ca + g * u,
            cb_hat,
            pi_hi_hat,
            da: g * s,
        };
        let y = carrier.ca * t - e.ck * td.alpha.pow([(n + 1) as u64]);
        let k = e.ck * td.alpha.pow([(2 * n) as u64]);
        let (_, z, d) = e.challenges(&a, &carrier, |c| s + c * u);
        assert!(verify(&a, &outs, &AggProof(carrier.compress(z, d, (y, k)))));
    }
}
