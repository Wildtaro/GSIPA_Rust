use crate::{AggProof, Evaluation};
use hgsipa_core::{bilinear::G1, message::Prepared};
use hgsipa_zk::equations;

pub fn verify(aux: &Prepared<'_>, outputs: &[G1], proof: &AggProof) -> bool {
    let p = &proof.0;
    let com = &p.commitment;
    let Ok(e) = Evaluation::new(aux, outputs, &com.cb_hat, &com.pi_hi_hat) else {
        return false;
    };
    let (c, _, delta) = e.challenges(aux, com, |_| p.za);
    equations::verify_equations(aux.crs(), e.ca, &e.ck, p, c, delta, false)
}
