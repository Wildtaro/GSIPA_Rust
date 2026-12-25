use crate::{AggProof, Evaluation};
use hgsipa_core::{bilinear::*, error::Error, message::Prepared};
use hgsipa_zk::equations::{self, Commitment};
use rand::Rng;

/// Equations (22)–(29). Row weights are derived only after the shared header.
pub fn prove<R: Rng>(
    aux: &Prepared<'_>,
    outputs: &[G1],
    b: &[Fr],
    rng: &mut R,
) -> Result<AggProof, Error> {
    let rb = Fr::rand(rng);
    let (cb_hat, pi_hi_hat) = equations::header(aux, b, rb)?;
    let e = Evaluation::new(aux, outputs, &cb_hat, &pi_hi_hat)?;
    let (ra, s) = (Fr::rand(rng), Fr::rand(rng));
    let com = Commitment {
        ca: e.ca + g1_generator() * ra,
        cb_hat,
        pi_hi_hat,
        da: g1_generator() * s,
    };
    let local = equations::responses(aux, b, &e.weights, e.ca, ra, rb, None)?;
    let (_, z, d) = e.challenges(aux, &com, |c| s + c * ra);
    Ok(AggProof(com.compress(z, d, local)))
}
