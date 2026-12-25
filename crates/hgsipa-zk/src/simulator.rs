//! Appendix A.7 and H15. Only compiled for local tests of honest statements.
use super::*;
use hgsipa_core::{
    crs::CRS,
    message::{generate_rows, Mode},
    wire::{decode, encode},
};
use rand::{rngs::StdRng, SeedableRng};

#[test]
fn honest_single_masked_and_appendix_roundtrips() {
    let mut rng = StdRng::seed_from_u64(20261225);
    for (n, q) in [(2, 1), (2, 2), (3, 1), (3, 3), (8, 4), (8, 8)] {
        let (crs, td) = CRS::generate_for_simulation(n, &mut rng).unwrap();
        for mode in [Mode::Standard, Mode::Masked] {
            if n < 3 && mode.is_masked() {
                continue;
            }
            let (rows, scalars) = generate_rows(&crs, q, 1, mode, &mut rng).unwrap();
            let a = Prepared::new(&crs, &rows, mode).unwrap();
            let b: Vec<_> = (0..q).map(|_| Fr::rand(&mut rng)).collect();
            let g = g1_generator();
            let exact = g * scalars[0].iter().zip(&b).map(|(x, y)| *x * y).sum::<Fr>();
            assert_eq!(
                exact,
                rows[0]
                    .messages
                    .iter()
                    .zip(&b)
                    .map(|(m, x)| m.m0 * x)
                    .sum::<G1>()
            );
            let (proof, out) = if mode.is_masked() {
                let (proof, out, rho) = masked::prove(&a, &exact, &b, &mut rng).unwrap();
                assert_eq!(out, exact + *crs.g1_power(1).unwrap() * rho);
                (proof, out)
            } else {
                (prove(&a, &exact, &b, &mut rng).unwrap(), exact)
            };
            let check = |p: &SingleProof| {
                if mode.is_masked() {
                    masked::verify(&a, &out, p)
                } else {
                    verify(&a, &out, p)
                }
            };
            let mut bytes = encode(&proof);
            assert_eq!(bytes.len(), 368);
            let copy = decode::<SingleProof>(&bytes).unwrap();
            assert_eq!(copy, proof);
            bytes.push(0);
            assert!(decode::<SingleProof>(&bytes).is_err());
            let start = pairing_count();
            assert!(check(&copy));
            assert_eq!(pairing_count() - start, 4);
            let com = &proof.commitment;
            for domain in [b"H_A".as_slice(), b"H_eq".as_slice()] {
                let mut reference = b"HGSIPA/v1".to_vec();
                reference.push(domain.len() as u8);
                reference.extend(domain);
                reference.extend(crs.id());
                reference.extend(a.digest());
                reference.extend(encode(&out));
                reference.extend(encode(&com.ca));
                reference.extend(encode(&com.cb_hat));
                reference.extend(encode(&com.pi_hi_hat));
                reference.extend(encode(&com.da));
                assert_eq!(prefix(domain, &a, &out, com).into_bytes(), reference);
            }
            // A.7 uses the setup state but only the public inputs of this true statement.
            let (u, t, s) = (Fr::rand(&mut rng), Fr::rand(&mut rng), Fr::rand(&mut rng));
            let carrier = Commitment {
                ca: rows[0].ca + g * u,
                cb_hat: g2_generator() * t,
                pi_hi_hat: *crs.g2_power(n).unwrap() * t,
                da: g * s,
            };
            let y = carrier.ca * t - out * td.alpha.pow([(n + 1) as u64]);
            let k = out
                * td.alpha
                    .pow([(2 * n - usize::from(mode.is_masked())) as u64]);
            let (_, z, d) = challenges(&a, &out, &carrier, |c| s + c * u);
            assert!(check(&carrier.compress(z, d, (y, k))));
        }
    }
}

#[test]
fn statement_dimensions_and_modes() {
    let mut rng = StdRng::seed_from_u64(75);
    let crs = CRS::generate(4, &mut rng).unwrap();
    let (rows, _) = generate_rows(&crs, 2, 1, Mode::Standard, &mut rng).unwrap();
    let a = Prepared::new(&crs, &rows, Mode::Standard).unwrap();
    let output = rows[0].messages[0].m0;
    assert!(matches!(
        prove(&a, &output, &[Fr::ONE], &mut rng),
        Err(Error::DimensionMismatch { .. })
    ));
    assert_eq!(
        masked::prove(&a, &output, &[Fr::ONE, Fr::ZERO], &mut rng),
        Err(Error::InvalidMode)
    );
    let p = prove(&a, &output, &[Fr::ONE, Fr::ZERO], &mut rng).unwrap();
    assert!(verify(&a, &output, &p));
    assert!(!masked::verify(&a, &output, &p));
    assert!(!verify(&a, &rows[0].messages[1].m0, &p));
}
