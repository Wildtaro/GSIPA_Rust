//! Bilinear folding (§3.5) and masked folded outputs (Appendix A.6).
//!
//! Use `Prepared::new` with mode `Fold` or `MaskedFold` before calling
//! [prove] and [verify]. The prepared matrix fixes row order and caches
//! both the public statement digest and D_F.

use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use hgsipa_core::bilinear::{g1_generator, Fr, G1, G2};
use hgsipa_core::message::Prepared;
use hgsipa_core::transcript::Transcript;

mod fold_prove;
mod fold_verify;
mod masked;
#[cfg(test)]
mod simulator;
#[cfg(test)]
mod tests;

pub use fold_prove::prove;
pub use fold_verify::verify;
pub use masked::mask_folded_output;

/// Eq. (32l) in transmission order. The caller supplies the output separately.
#[derive(Clone, Debug, PartialEq, Eq, CanonicalSerialize, CanonicalDeserialize)]
pub struct FoldProof {
    pub ca_m: G1,
    pub cm_hat: G2,
    pub cf: G1,
    pub pi_f_hi_hat: G2,
    pub df_a: G1,
    pub zf_a: Fr,
    pub pi_f_eq: G1,
    pub cb_hat: G2,
    pub pi_hi_hat: G2,
    pub pi_bf_eq: G1,
}

// These four intermediate group elements stay on the prover.
struct Responses {
    fold_y: G1,
    fold_d: G1,
    main_y: G1,
    main_k: G1,
}

impl FoldProof {
    /// Eq. (32e) uses a separate challenge domain and the cached D_F.
    fn carrier_transcript(&self, z: &Prepared<'_>, df: &G1) -> Transcript {
        Transcript::new(b"H_F,A", z.crs().id(), z.digest())
            .append(df)
            .append(&self.cf)
            .append(&self.df_a)
    }

    /// The six common fields in (32f) and (32j).
    fn prefix(&self, z: &Prepared<'_>, domain: &'static [u8]) -> Transcript {
        Transcript::new(domain, z.crs().id(), z.digest())
            .append(&self.ca_m)
            .append(&self.cm_hat)
            .append(&self.cf)
            .append(&self.pi_f_hi_hat)
            .append(&self.df_a)
            .append(&self.zf_a)
    }

    fn fold_transcript(&self, z: &Prepared<'_>) -> Transcript {
        self.prefix(z, b"H_F")
    }

    fn main_transcript(&self, z: &Prepared<'_>, output: &G1) -> Transcript {
        self.prefix(z, b"H_bf")
            .append(&self.pi_f_eq)
            .append(&self.cb_hat)
            .append(&self.pi_hi_hat)
            .append(output)
    }

    /// Fill the carrier and compressed responses in challenge order.
    fn finish(
        mut self,
        z: &Prepared<'_>,
        df: &G1,
        output: &G1,
        carrier_blinding: Fr,
        nonce: Fr,
        responses: &Responses,
    ) -> Self {
        self.df_a = g1_generator() * nonce;
        self.zf_a = nonce + self.carrier_transcript(z, df).challenge() * carrier_blinding;
        let (fm, _, fd) = self.fold_transcript(z).triple();
        self.pi_f_eq = responses.fold_y * (-fm) + responses.fold_d * (-fd);
        let (bm, _, bk) = self.main_transcript(z, output).triple();
        self.pi_bf_eq = responses.main_y * (-bm) + responses.main_k * (-bk);
        self
    }
}
