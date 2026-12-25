use crate::{challenges, check, equations, SingleProof};
use hgsipa_core::{bilinear::G1, message::Prepared};

pub fn verify(aux: &Prepared<'_>, output: &G1, proof: &SingleProof) -> bool {
    verify_inner(aux, output, proof, false)
}

pub(crate) fn verify_inner(
    aux: &Prepared<'_>,
    output: &G1,
    proof: &SingleProof,
    masked: bool,
) -> bool {
    if check(aux, masked).is_err() {
        return false;
    }
    let (c, _, delta) = challenges(aux, output, &proof.commitment, |_| proof.za);
    equations::verify_equations(aux.crs(), aux.rows()[0].ca, output, proof, c, delta, masked)
}
