//! Single proof (§3.3). Only the six fields in (16) travel on the wire.
pub mod equations;
pub mod masked;
mod prove;
mod verify;
pub use equations::Proof as SingleProof;
pub use prove::prove;
pub use verify::verify;
#[cfg(test)]
mod simulator;

use equations::Commitment;
use hgsipa_core::{bilinear::*, error::Error, message::Prepared, transcript::Transcript};

fn check(aux: &Prepared<'_>, masked: bool) -> Result<(), Error> {
    if aux.mode().is_fold() || aux.mode().is_masked() != masked || aux.l() != 1 {
        return Err(Error::InvalidMode);
    }
    Ok(())
}

/// Equations (14) and (15). The public output is supplied by the caller.
fn prefix(domain: &'static [u8], aux: &Prepared<'_>, output: &G1, c: &Commitment) -> Transcript {
    Transcript::new(domain, aux.crs().id(), aux.digest())
        .append(output)
        .append(&c.ca)
        .append(&c.cb_hat)
        .append(&c.pi_hi_hat)
        .append(&c.da)
}

fn challenges(
    aux: &Prepared<'_>,
    output: &G1,
    c: &Commitment,
    z: impl FnOnce(Fr) -> Fr,
) -> (Fr, Fr, (Fr, Fr, Fr)) {
    let challenge = prefix(b"H_A", aux, output, c).challenge();
    let za = z(challenge);
    let triple = prefix(b"H_eq", aux, output, c)
        .append(&za)
        .append(&challenge)
        .triple();
    (challenge, za, triple)
}
