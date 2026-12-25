//! (20a)–(20b), (H9)–(H12). The opening is local and is not encoded with the proof.
use crate::{check, prove::prove_inner, verify::verify_inner, SingleProof};
use hgsipa_core::{bilinear::*, error::Error, message::Prepared};
use rand::Rng;

pub fn prove<R: Rng>(
    aux: &Prepared<'_>,
    exact: &G1,
    b: &[Fr],
    rng: &mut R,
) -> Result<(SingleProof, G1, Fr), Error> {
    check(aux, true)?;
    let rho = Fr::rand(rng);
    let output = *exact + *aux.crs().g1_power(1).unwrap() * rho;
    Ok((prove_inner(aux, &output, b, Some(rho), rng)?, output, rho))
}

pub fn verify(aux: &Prepared<'_>, output: &G1, proof: &SingleProof) -> bool {
    verify_inner(aux, output, proof, true)
}
