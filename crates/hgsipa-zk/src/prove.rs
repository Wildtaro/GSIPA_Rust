use crate::{
    challenges, check,
    equations::{self, Commitment},
    SingleProof,
};
use hgsipa_core::{bilinear::*, error::Error, message::Prepared};
use rand::Rng;

pub fn prove<R: Rng>(
    aux: &Prepared<'_>,
    output: &G1,
    b: &[Fr],
    rng: &mut R,
) -> Result<SingleProof, Error> {
    prove_inner(aux, output, b, None, rng)
}

pub(crate) fn prove_inner<R: Rng>(
    aux: &Prepared<'_>,
    output: &G1,
    b: &[Fr],
    mask: Option<Fr>,
    rng: &mut R,
) -> Result<SingleProof, Error> {
    check(aux, mask.is_some())?;
    let (ra, rb, s) = (Fr::rand(rng), Fr::rand(rng), Fr::rand(rng));
    let base = aux.rows()[0].ca;
    let (cb_hat, pi_hi_hat) = equations::header(aux, b, rb)?;
    let com = Commitment {
        ca: base + g1_generator() * ra,
        cb_hat,
        pi_hi_hat,
        da: g1_generator() * s,
    };
    let local = equations::responses(aux, b, &[Fr::ONE], base, ra, rb, mask)?;
    let (_, z, delta) = challenges(aux, output, &com, |c| s + c * ra);
    Ok(com.compress(z, delta, local))
}
