use ark_ff::{UniformRand, Zero};
use gsipa_core::{g1_generator, CRS, G1};
use rand::Rng;

/// Public parameters for Scheme 4, with an independent base S = crs.g1_base.
#[derive(Clone)]
pub struct DTVRFParams {
    pub crs: CRS,
    pub q: usize,
}

pub fn setup<R: Rng>(q: usize, rng: &mut R) -> DTVRFParams {
    assert!(q > 0, "empty DT-VRF registry");
    let s = loop {
        let candidate = G1::rand(rng);
        if !candidate.is_zero() && candidate != g1_generator() {
            break candidate;
        }
    };
    let (crs, _) = CRS::generate_with_base(q, s, rng);
    DTVRFParams { crs, q }
}
