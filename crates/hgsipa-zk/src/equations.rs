//! Common arithmetic of (12)–(20) and (22)–(32), in additive notation.
use ark_ec::{CurveGroup, VariableBaseMSM};
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use hgsipa_core::{bilinear::*, crs::CRS, error::Error, message::Prepared};

/// The first two points form the randomized header.
#[derive(Clone, Debug, PartialEq, Eq, CanonicalSerialize, CanonicalDeserialize)]
pub struct Commitment {
    pub ca: G1,
    pub cb_hat: G2,
    pub pi_hi_hat: G2,
    pub da: G1,
}

#[derive(Clone, Debug, PartialEq, Eq, CanonicalSerialize, CanonicalDeserialize)]
pub struct Proof {
    pub commitment: Commitment,
    pub za: Fr,
    pub pi_eq: G1,
}

impl Commitment {
    pub fn compress(self, za: Fr, (dm, _, dk): (Fr, Fr, Fr), (y, k): (G1, G1)) -> Proof {
        Proof {
            commitment: self,
            za,
            pi_eq: y * (-dm) + k * (-dk),
        }
    }
}

pub fn msm(points: &[G1], weights: &[Fr]) -> G1 {
    G1::msm(&G1::normalize_batch(points), weights).expect("one weight per point")
}

/// Shared commitment and shifted response, (12) and (22).
pub fn header(aux: &Prepared<'_>, b: &[Fr], rb: Fr) -> Result<(G2, G2), Error> {
    if b.len() != aux.q() {
        return Err(Error::DimensionMismatch {
            expected: aux.q(),
            got: b.len(),
        });
    }
    let crs = aux.crs();
    let n = crs.n();
    let mut cb = g2_generator() * rb;
    let mut hi = *crs.g2_power(n).unwrap() * rb;
    for (i, &x) in b.iter().enumerate() {
        cb += *crs.g2_power(n - i).unwrap() * x;
        hi += *crs.g2_power(2 * n - i).unwrap() * x;
    }
    Ok((cb, hi))
}

/// Uncompressed local responses of (13), (20b) or (26).
pub fn responses(
    aux: &Prepared<'_>,
    b: &[Fr],
    weights: &[Fr],
    base: G1,
    ra: Fr,
    rb: Fr,
    mask: Option<Fr>,
) -> Result<(G1, G1), Error> {
    if aux.mode().is_fold() || aux.mode().is_masked() != mask.is_some() {
        return Err(Error::InvalidMode);
    }
    for (expected, got) in [(aux.l(), weights.len()), (aux.q(), b.len())] {
        if got != expected {
            return Err(Error::DimensionMismatch { expected, got });
        }
    }
    let crs = aux.crs();
    let n = crs.n();
    let mut y = g1_generator() * (ra * rb) + base * rb;
    for (i, &x) in b.iter().enumerate() {
        y += *crs.g1_power(n - i).unwrap() * (ra * x);
    }
    let mut tags = Vec::new();
    let mut coeffs = Vec::new();
    let mut lifts = Vec::new();
    let mut terms = Vec::new();
    for (r, (row, &w)) in aux.rows().iter().zip(weights).enumerate() {
        for (j, msg) in row.messages.iter().enumerate() {
            lifts.push(if mask.is_some() {
                msg.v.expect("prepared masked lift")
            } else {
                msg.u
            });
            terms.push(w * b[j]);
            for (i, &bi) in b.iter().enumerate() {
                if i != j {
                    tags.push(aux.tag(r, j, n + 1 + j - i));
                    coeffs.push(w * bi);
                }
            }
        }
    }
    if !tags.is_empty() {
        y += msm(&tags, &coeffs);
    }
    let mut k = msm(&lifts, &terms);
    if let Some(rho) = mask {
        y -= *crs.g1_power(n + 2).unwrap() * rho;
        k += *crs.g1_power(2 * n).unwrap() * rho;
    }
    Ok((y, k))
}

/// (17)–(19) and (30)–(32). Both statement points are external to the proof.
pub fn verify_equations(
    crs: &CRS,
    base: G1,
    output: &G1,
    p: &Proof,
    c: Fr,
    (dm, dh, dk): (Fr, Fr, Fr),
    masked: bool,
) -> bool {
    let com = &p.commitment;
    let g = g1_generator();
    if g * p.za != com.da + (com.ca - base) * c {
        return false;
    }
    let n = crs.n();
    let qa = com.ca * dm + *crs.g1_power(n).unwrap() * dh;
    let qk = *crs.g2_power(2 * n - usize::from(masked)).unwrap() * dk
        - *crs.g2_power(n + 1).unwrap() * dm;
    pairing(&qa, &com.cb_hat)
        * pairing(output, &qk)
        * pairing(&p.pi_eq, &g2_generator())
        * pairing(&(g * (-dh)), &com.pi_hi_hat)
        == GT::ONE
}
