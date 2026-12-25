//! Joint proof for L public outputs with one shared scalar vector, §3.4.
mod aggr_prove;
mod aggr_verify;
#[cfg(test)]
mod simulator;
pub use aggr_prove::prove;
pub use aggr_verify::verify;

use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use hgsipa_core::{
    bilinear::*,
    error::Error,
    message::{Mode, Prepared},
    transcript::Transcript,
};
use hgsipa_zk::equations::{msm, Commitment, Proof};
use sha3::{Digest, Sha3_256};

#[derive(Clone, Debug, PartialEq, Eq, CanonicalSerialize, CanonicalDeserialize)]
pub struct AggProof(pub Proof);

/// Both linear evaluations in (24), on the same canonical row order.
struct Evaluation {
    z: [u8; 32],
    weights: Vec<Fr>,
    ca: G1,
    ck: G1,
}

impl Evaluation {
    fn new(aux: &Prepared<'_>, outputs: &[G1], cb: &G2, hi: &G2) -> Result<Self, Error> {
        if aux.mode() != Mode::Standard {
            return Err(Error::InvalidMode);
        }
        if outputs.len() != aux.l() {
            return Err(Error::DimensionMismatch {
                expected: aux.l(),
                got: outputs.len(),
            });
        }
        let mut hash = Sha3_256::new();
        hash.update(b"HGSIPA/Z/v1");
        hash.update(aux.digest());
        for point in outputs {
            point.serialize_compressed(&mut hash).expect("digest write");
        }
        let z = hash.finalize().into();
        let prefix = Transcript::new(b"H_row", aux.crs().id(), &z)
            .append(cb)
            .append(hi);
        let mut weights = vec![Fr::ONE];
        weights.extend((2..=aux.l()).map(|ell| prefix.clone().append(&(ell as u64)).challenge()));
        let bases: Vec<_> = aux.rows().iter().map(|row| row.ca).collect();
        Ok(Self {
            z,
            ca: msm(&bases, &weights),
            ck: msm(outputs, &weights),
            weights,
        })
    }

    // (27) and (28) share Z, lambda (one entry per row) and the ordered header.
    fn prefix(&self, domain: &'static [u8], aux: &Prepared<'_>, com: &Commitment) -> Transcript {
        Transcript::new(domain, aux.crs().id(), &self.z)
            .append(&self.weights)
            .append(&com.cb_hat)
            .append(&com.pi_hi_hat)
            .append(&com.ca)
    }
    fn challenges(
        &self,
        aux: &Prepared<'_>,
        com: &Commitment,
        z: impl FnOnce(Fr) -> Fr,
    ) -> (Fr, Fr, (Fr, Fr, Fr)) {
        let c = self.prefix(b"H_A", aux, com).append(&com.da).challenge();
        let za = z(c);
        let d = self
            .prefix(b"H_agg", aux, com)
            .append(&self.ck)
            .append(&com.da)
            .append(&za)
            .append(&c)
            .triple();
        (c, za, d)
    }
}
