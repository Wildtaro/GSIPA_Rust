//! Appendix A.7 (62)–(64) and A.6 (H20), exercised only in normal
//! roundtrip tests on true outputs from the local setup.

use hgsipa_core::bilinear::{g1_generator, g2_generator, Field, Fr, UniformRand, G1};
use hgsipa_core::crs::Trapdoor;
use hgsipa_core::message::Prepared;
use rand::Rng;

use crate::{FoldProof, Responses};

pub(super) fn simulate<R: Rng>(
    z: &Prepared<'_>,
    td: &Trapdoor,
    output: &G1,
    rng: &mut R,
) -> FoldProof {
    let df = z.df().expect("prepared fold rows");
    let n = z.crs().n();
    let p = g1_generator();
    let p_hat = g2_generator();
    let bn_hat = *z.crs().g2_power(n).unwrap();
    let u = Fr::rand(rng);
    let s = Fr::rand(rng);
    let t = Fr::rand(rng);
    let v = Fr::rand(rng);
    let ca_m = p * u;
    let cf = p * v + df;
    let target = td.alpha.pow([(n + 1) as u64]);
    let shift = 2 * n - usize::from(z.mode().is_masked());
    let responses = Responses {
        fold_y: cf * s - ca_m * target,
        fold_d: ca_m * td.alpha.pow([(2 * n - z.q()) as u64]),
        main_y: ca_m * t - *output * target,
        main_k: *output * td.alpha.pow([shift as u64]),
    };

    FoldProof {
        ca_m,
        cm_hat: p_hat * s,
        cf,
        pi_f_hi_hat: bn_hat * s,
        cb_hat: p_hat * t,
        pi_hi_hat: bn_hat * t,
        df_a: G1::default(),
        zf_a: Fr::default(),
        pi_f_eq: G1::default(),
        pi_bf_eq: G1::default(),
    }
    .finish(z, &df, output, v, Fr::rand(rng), &responses)
}
