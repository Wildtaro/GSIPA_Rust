//! Equations (32a)–(32l) with the optional output changes of (H16)–(H17).

use hgsipa_core::bilinear::{g1_generator, g2_generator, Fr, UniformRand, G1};
use hgsipa_core::error::Error;
use hgsipa_core::message::Prepared;
use rand::Rng;

use crate::{mask_folded_output, FoldProof, Responses};

/// Produce a proof, the new folded output, and its optional private opening.
/// The opening stays with the prover. The two modes share the same wire type.
pub fn prove<R: Rng>(
    z: &Prepared<'_>,
    m: &[Fr],
    b: &[Fr],
    rng: &mut R,
) -> Result<(FoldProof, G1, Option<Fr>), Error> {
    prove_inner(z, m, b, rng, |_, _, _| {})
}

/// The internal observer lets tests check all six uncompressed equations
/// without adding diagnostic fields to the transmitted proof.
pub(super) fn prove_inner<R: Rng>(
    z: &Prepared<'_>,
    m: &[Fr],
    b: &[Fr],
    rng: &mut R,
    inspect: impl FnOnce(&FoldProof, &G1, &Responses),
) -> Result<(FoldProof, G1, Option<Fr>), Error> {
    let df = z.df().ok_or(Error::InvalidMode)?;
    let q = z.q();
    for (expected, got) in [(z.l(), m.len()), (q, b.len())] {
        if expected != got {
            return Err(Error::DimensionMismatch { expected, got });
        }
    }
    let crs = z.crs();
    let n = crs.n();
    // Prepared validated (32a) before storing the tag table and D_F.
    let tau = |row: usize| 1 + (row + 1) * (q + 1);
    let g1 = |i| *crs.g1_power(i).expect("fold power within CRS support");
    let g2 = |i| *crs.g2_power(i).expect("fold power within CRS support");
    let p = g1_generator();
    let p_hat = g2_generator();
    let rf = Fr::rand(rng);
    let rs = Fr::rand(rng);
    let rfa = Fr::rand(rng);
    let rb = Fr::rand(rng);

    // (32c) and (32d). Slice indices are zero-based. In the equations
    // a message at position j has one-based exponent j+1.
    let mut ca_m = p * rf;
    let mut cm_hat = p_hat * rs + g2(n) * rf;
    let cf = p * rfa + df;
    let mut pi_f_hi_hat = g2(n) * rs + g2(2 * n) * rf;
    let mut fold_y = p * (rfa * rs) + g1(n) * (rfa * rf) + df * rs;
    let mut fold_d = g1(2 * n - q) * rf;
    for (ell, &weight) in m.iter().enumerate() {
        let t = tau(ell);
        ca_m += z.rows()[ell].ca * weight;
        cm_hat += g2(n + 1 - t) * weight;
        pi_f_hi_hat += g2(2 * n + 1 - t) * weight;
        fold_y += g1(n + 1 - t) * (rfa * weight) + g1(n + 2 - t) * weight;
        for j in 0..q {
            fold_y += z.tag(ell, j, n + t + j + 1) * rf;
            fold_d += z.tag(ell, j, 2 * n - q + j + 1) * weight;
        }
        // Cross terms in (32d) take tags from u and the weight from ell.
        for u in 0..z.l() {
            if u != ell {
                for j in 0..q {
                    let k = n + 1 + tau(u) - t + j + 1;
                    fold_y += z.tag(u, j, k) * weight;
                }
            }
        }
    }

    // (32h) and (32i). In additive notation the two terms in P*r_F*r_B
    // cancel, leaving C_A^[m] * r_B plus the public shift terms.
    let mut cb_hat = p_hat * rb;
    let mut pi_hi_hat = g2(n) * rb;
    let mut output = G1::default();
    let mut main_y = ca_m * rb;
    let mut main_k = G1::default();
    let masked = z.mode().is_masked();
    for (i, &bi) in b.iter().enumerate() {
        cb_hat += g2(n - i) * bi;
        pi_hi_hat += g2(2 * n - i) * bi;
        main_y += g1(n - i) * (rf * bi);
        for (ell, &weight) in m.iter().enumerate() {
            let factor = weight * bi;
            let msg = &z.rows()[ell].messages[i];
            output += msg.m0 * factor;
            let lift = if masked {
                msg.v.ok_or(Error::InvalidMode)?
            } else {
                msg.u
            };
            main_k += lift * factor;
            for j in 0..q {
                if j != i {
                    main_y += z.tag(ell, j, n - i + j + 1) * factor;
                }
            }
        }
    }
    let opening = if masked {
        let (commitment, rho) = mask_folded_output(crs, &output, rng)?;
        output = commitment;
        main_y -= g1(n + 2) * rho;
        main_k += g1(2 * n) * rho;
        Some(rho)
    } else {
        None
    };

    let responses = Responses {
        fold_y,
        fold_d,
        main_y,
        main_k,
    };
    let proof = FoldProof {
        ca_m,
        cm_hat,
        cf,
        pi_f_hi_hat,
        cb_hat,
        pi_hi_hat,
        df_a: G1::default(),
        zf_a: Fr::default(),
        pi_f_eq: G1::default(),
        pi_bf_eq: G1::default(),
    }
    .finish(z, &df, &output, rfa, Fr::rand(rng), &responses);
    inspect(&proof, &output, &responses);
    Ok((proof, output, opening))
}
