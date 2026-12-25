//! Online verification uses the CRS ID, matrix digest and D_F cached by Prepared.

use hgsipa_core::bilinear::{g1_generator, g2_generator, pairing, Field, G1, GT};
use hgsipa_core::message::Prepared;

use crate::FoldProof;

/// Verify the public output and (32l) against a previously accepted matrix.
/// A successful call evaluates exactly four pairing terms for each equation.
pub fn verify(z: &Prepared<'_>, output: &G1, proof: &FoldProof) -> bool {
    let Some(df) = z.df() else {
        return false;
    };
    let p = g1_generator();
    let p_hat = g2_generator();
    let cfa = proof.carrier_transcript(z, &df).challenge();
    if p * proof.zf_a != proof.df_a + (proof.cf - df) * cfa {
        return false;
    }

    // Eq. (32m)
    let crs = z.crs();
    let n = crs.n();
    let bn = *crs.g1_power(n).expect("CRS includes B_N");
    let g2 = |i| *crs.g2_power(i).expect("fold power within CRS support");
    let target = g2(n + 1);
    let (fm, fh, fd) = proof.fold_transcript(z).triple();
    let lhs = proof.cf * fm + bn * fh;
    let rhs = g2(2 * n - z.q()) * fd - target * fm;
    let fold = pairing(&lhs, &proof.cm_hat)
        * pairing(&proof.ca_m, &rhs)
        * pairing(&proof.pi_f_eq, &p_hat)
        * pairing(&(p * (-fh)), &proof.pi_f_hi_hat);
    if fold != GT::ONE {
        return false;
    }

    // Eq. (32n), with the modified output factor of Appendix A.6 when masked.
    let (bm, bh, bk) = proof.main_transcript(z, output).triple();
    let shift = 2 * n - usize::from(z.mode().is_masked());
    let lhs = proof.ca_m * bm + bn * bh;
    let rhs = g2(shift) * bk - target * bm;
    pairing(&lhs, &proof.cb_hat)
        * pairing(output, &rhs)
        * pairing(&proof.pi_bf_eq, &p_hat)
        * pairing(&(p * (-bh)), &proof.pi_hi_hat)
        == GT::ONE
}
