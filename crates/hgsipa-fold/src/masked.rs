//! Masked output commitment in (32o) and (H16).

use hgsipa_core::bilinear::{Fr, UniformRand, G1};
use hgsipa_core::crs::CRS;
use hgsipa_core::error::Error;
use rand::Rng;

/// Commit to a folded output using B_1 and return the private opening.
pub fn mask_folded_output<R: Rng>(crs: &CRS, output: &G1, rng: &mut R) -> Result<(G1, Fr), Error> {
    if crs.n() < 3 {
        return Err(Error::CapacityExceeded {
            detail: "masked outputs require N >= 3".into(),
        });
    }
    let rho = Fr::rand(rng);
    let b1 = *crs.g1_power(1).expect("CRS includes B_1");
    Ok((*output + b1 * rho, rho))
}
