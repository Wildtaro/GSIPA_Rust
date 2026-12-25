use super::*;
use hgsipa_core::bilinear::{g2_generator, pairing, pairing_count, UniformRand};
use hgsipa_core::crs::CRS;
use hgsipa_core::error::Error;
use hgsipa_core::message::{generate_rows, Mode};
use hgsipa_core::wire::{decode, encode};
use rand::{rngs::StdRng, SeedableRng};

fn check_equations(z: &Prepared<'_>, proof: &FoldProof, output: &G1, r: &Responses) {
    let crs = z.crs();
    let n = crs.n();
    let p = g1_generator();
    let ph = g2_generator();
    let bn = crs.g1_power(n).unwrap();
    let target = crs.g2_power(n + 1).unwrap();
    let shift = if z.mode() == Mode::MaskedFold {
        2 * n - 1
    } else {
        2 * n
    };
    assert_eq!(
        pairing(&proof.cf, &proof.cm_hat),
        pairing(&r.fold_y, &ph) * pairing(&proof.ca_m, target)
    );
    assert_eq!(pairing(bn, &proof.cm_hat), pairing(&p, &proof.pi_f_hi_hat));
    assert_eq!(
        pairing(&proof.ca_m, crs.g2_power(2 * n - z.q()).unwrap()),
        pairing(&r.fold_d, &ph)
    );
    assert_eq!(
        pairing(&proof.ca_m, &proof.cb_hat),
        pairing(&r.main_y, &ph) * pairing(output, target)
    );
    assert_eq!(pairing(bn, &proof.cb_hat), pairing(&p, &proof.pi_hi_hat));
    assert_eq!(
        pairing(output, crs.g2_power(shift).unwrap()),
        pairing(&r.main_k, &ph)
    );
}

fn check_grid(mode: Mode) {
    let mut rng = StdRng::seed_from_u64(20261225);
    for (l, q) in [(1, 1), (1, 2), (2, 1), (2, 2), (2, 4), (3, 3), (4, 2)] {
        for extra in [0, 2] {
            let n = (l + 1) * (q + 1) + extra;
            let (crs, td) = CRS::generate_for_simulation(n, &mut rng).unwrap();
            let (rows, scalars) = generate_rows(&crs, q, l, mode, &mut rng).unwrap();
            let z = Prepared::new(&crs, &rows, mode).unwrap();
            let m: Vec<_> = (0..l).map(|_| Fr::rand(&mut rng)).collect();
            let b: Vec<_> = (0..q).map(|_| Fr::rand(&mut rng)).collect();
            let (proof, output, opening) =
                fold_prove::prove_inner(&z, &m, &b, &mut rng, |pr, out, r| {
                    check_equations(&z, pr, out, r)
                })
                .unwrap();
            let mut expected_df = *crs.g1_power(1).unwrap();
            let mut exponent = Fr::default();
            for (u, row) in scalars.iter().enumerate() {
                for (j, a) in row.iter().enumerate() {
                    let k = j + 2 + (u + 1) * (q + 1);
                    expected_df += *crs.g1_power(k).unwrap() * a;
                    exponent += m[u] * a * b[j];
                }
            }
            assert_eq!(z.df(), Some(expected_df));
            let expected = g1_generator() * exponent;
            assert_eq!(opening.is_some(), mode.is_masked());
            if let Some(rho) = opening {
                assert_eq!(output, expected + *crs.g1_power(1).unwrap() * rho);
                let (masked, x) = mask_folded_output(&crs, &expected, &mut rng).unwrap();
                assert_eq!(masked, expected + *crs.g1_power(1).unwrap() * x);
            } else {
                assert_eq!(output, expected);
            }

            let bytes = encode(&proof);
            assert_eq!(bytes.len(), 656);
            let decoded: FoldProof = decode(&bytes).unwrap();
            assert_eq!(decoded, proof);
            let frame = encode(&(output, proof));
            assert_eq!(frame.len(), 704);
            let (out, pi): (G1, FoldProof) = decode(&frame).unwrap();
            assert_eq!((&out, &pi), (&output, &decoded));
            let count = pairing_count();
            assert!(verify(&z, &out, &pi));
            assert_eq!(pairing_count() - count, 8);
            let sim = simulator::simulate(&z, &td, &output, &mut rng);
            assert!(verify(&z, &output, &sim));
        }
    }
}

#[test]
fn fold_grid_minimum_and_extra_capacity() {
    check_grid(Mode::Fold);
}

#[test]
fn masked_fold_grid_minimum_and_extra_capacity() {
    check_grid(Mode::MaskedFold);
}

#[test]
fn supplied_dimensions_must_match_the_accepted_rows() {
    let mut rng = StdRng::seed_from_u64(123);
    let crs = CRS::generate(6, &mut rng).unwrap();
    let (rows, _) = generate_rows(&crs, 2, 1, Mode::Fold, &mut rng).unwrap();
    let z = Prepared::new(&crs, &rows, Mode::Fold).unwrap();
    let f = Fr::from(1u64);
    assert_eq!(
        prove(&z, &[], &[f, f], &mut rng),
        Err(Error::DimensionMismatch {
            expected: 1,
            got: 0
        })
    );
    assert_eq!(
        prove(&z, &[f], &[f], &mut rng),
        Err(Error::DimensionMismatch {
            expected: 2,
            got: 1
        })
    );
}

#[test]
fn fold_preimages_follow_32e_32f_32j() {
    let mut rng = StdRng::seed_from_u64(321);
    let crs = CRS::generate(9, &mut rng).unwrap();
    let (rows, _) = generate_rows(&crs, 2, 2, Mode::Fold, &mut rng).unwrap();
    let z = Prepared::new(&crs, &rows, Mode::Fold).unwrap();
    let m = [Fr::from(1u64), Fr::from(2u64)];
    let b = [Fr::from(3u64), Fr::from(4u64)];
    let (proof, output, _) = prove(&z, &m, &b, &mut rng).unwrap();
    let df = z.df().unwrap();
    // Construct each sequence directly from the manuscript, without the
    // production transcript encoder. Each canonical field is fixed width.
    macro_rules! reference {
        ($domain:literal, $($value:expr),+ $(,)?) => {{
            let mut bytes = b"HGSIPA/v1".to_vec();
            bytes.push($domain.len() as u8);
            bytes.extend_from_slice($domain);
            bytes.extend_from_slice(crs.id());
            bytes.extend_from_slice(z.digest());
            $($value.serialize_compressed(&mut bytes).unwrap();)+
            bytes
        }};
    }
    assert_eq!(
        proof.carrier_transcript(&z, &df).into_bytes(),
        reference!(b"H_F,A", df, proof.cf, proof.df_a)
    );
    assert_eq!(
        proof.fold_transcript(&z).into_bytes(),
        reference!(
            b"H_F",
            proof.ca_m,
            proof.cm_hat,
            proof.cf,
            proof.pi_f_hi_hat,
            proof.df_a,
            proof.zf_a
        )
    );
    assert_eq!(
        proof.main_transcript(&z, &output).into_bytes(),
        reference!(
            b"H_bf",
            proof.ca_m,
            proof.cm_hat,
            proof.cf,
            proof.pi_f_hi_hat,
            proof.df_a,
            proof.zf_a,
            proof.pi_f_eq,
            proof.cb_hat,
            proof.pi_hi_hat,
            output
        )
    );
}
