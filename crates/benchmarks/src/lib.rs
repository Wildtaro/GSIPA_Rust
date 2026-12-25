//! One fixed certified matrix per group, fresh vectors and proof randomness per trial.
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use hgsipa_core::{
    bilinear::*,
    crs::CRS,
    error::Error,
    message::{generate_rows, validate_shape, Mode, Prepared},
    wire::{decode, encode},
};
use rand::{rngs::StdRng, SeedableRng};
use std::time::Instant;

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;
const HEADER:&str="mode,n,q,l,seed,trial,setup_ns,generate_ns,prepare_ns,prove_ns,verify_ns,full_ns,proof_bytes,output_bytes,pairings,ok";

pub struct Group<'a> {
    pub name: &'a str,
    pub n: usize,
    pub q: usize,
    pub l: usize,
    pub seed: u64,
    pub runs: usize,
    pub warmup: usize,
}

fn timed<T>(f: impl FnOnce() -> T) -> (T, u128) {
    let start = Instant::now();
    let result = f();
    (result, start.elapsed().as_nanos())
}

fn vector(rng: &mut StdRng, n: usize) -> Vec<Fr> {
    (0..n).map(|_| Fr::rand(rng)).collect()
}

fn dot(a: &[Fr], b: &[Fr]) -> Fr {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(&x, &y)| x * y).sum()
}

struct Observation {
    prove: u128,
    verify: u128,
    full: u128,
    proof_bytes: usize,
    output_bytes: usize,
    pairings: u64,
}

fn checked<T: CanonicalSerialize + CanonicalDeserialize + PartialEq>(x: &T) -> Outcome<(T, usize)> {
    let bytes = encode(x);
    let copy = decode::<T>(&bytes)?;
    if copy != *x {
        return Err("wire roundtrip mismatch".into());
    }
    Ok((copy, bytes.len()))
}

/// Time verification of a deserialized proof. The second timer includes all
/// message checks and initialization of a fresh Prepared instance, not CRS setup.
fn measure<P: CanonicalSerialize + CanonicalDeserialize + PartialEq>(
    aux: &Prepared<'_>,
    proof: P,
    prove: u128,
    output_bytes: usize,
    verify: impl Fn(&Prepared<'_>, &P) -> bool,
) -> Outcome<Observation> {
    let (proof, proof_bytes) = checked(&proof)?;
    let fold = aux.mode().is_fold();
    let before = pairing_count();
    let (ok, online) = timed(|| verify(aux, &proof));
    let pairings = pairing_count() - before;
    let (full_ok, full) = timed(|| -> Result<_, Error> {
        let fresh = Prepared::new(aux.crs(), aux.rows(), aux.mode())?;
        Ok(verify(&fresh, &proof))
    });
    if !ok || !full_ok? {
        return Err(Error::VerificationFailed.into());
    }
    let observed = (proof_bytes, output_bytes, pairings);
    if observed != if fold { (656, 48, 8) } else { (368, 0, 4) } {
        return Err(format!("unexpected wire bytes / pairs: {observed:?}").into());
    }
    Ok(Observation {
        prove,
        verify: online,
        full,
        proof_bytes,
        output_bytes,
        pairings,
    })
}

fn trial(
    name: &str,
    aux: &Prepared<'_>,
    secrets: &[Vec<Fr>],
    rng: &mut StdRng,
) -> Outcome<Observation> {
    let b = vector(rng, aux.q());
    // Build independent reference outputs from the local test fixture, outside timers.
    let values: Vec<Fr> = secrets.iter().map(|s| dot(s, &b)).collect();
    let p = g1_generator();
    let base = *aux.crs().g1_power(1).unwrap();
    if aux.mode().is_fold() {
        let m = vector(rng, aux.l());
        let (proof, t) = timed(|| hgsipa_fold::prove(aux, &m, &b, rng));
        let (proof, output, rho) = proof?;
        if rho.is_some() != aux.mode().is_masked()
            || output != p * dot(&values, &m) + base * rho.unwrap_or_default()
        {
            return Err("folded output mismatch".into());
        }
        let (output, bytes) = checked(&output)?;
        measure(aux, proof, t, bytes, |a, f| {
            hgsipa_fold::verify(a, &output, f)
        })
    } else if name == "aggregate" {
        let outputs: Vec<_> = values.iter().map(|v| p * v).collect();
        let (proof, t) = timed(|| hgsipa_agg::prove(aux, &outputs, &b, rng));
        measure(aux, proof?, t, 0, |a, f| hgsipa_agg::verify(a, &outputs, f))
    } else {
        let exact = p * values[0];
        if aux.mode().is_masked() {
            let (proof, t) = timed(|| hgsipa_zk::masked::prove(aux, &exact, &b, rng));
            let (proof, output, rho) = proof?;
            if output != exact + base * rho {
                return Err("masked output mismatch".into());
            }
            measure(aux, proof, t, 0, |a, f| {
                hgsipa_zk::masked::verify(a, &output, f)
            })
        } else {
            let (proof, t) = timed(|| hgsipa_zk::prove(aux, &exact, &b, rng));
            measure(aux, proof?, t, 0, |a, f| hgsipa_zk::verify(a, &exact, f))
        }
    }
}

pub fn sample(g: Group<'_>, mut out: impl std::io::Write) -> Outcome<()> {
    let Group {
        name,
        n,
        q,
        l,
        seed,
        runs,
        warmup,
    } = g;
    let mode = match name {
        "single" if l == 1 => Mode::Standard,
        "masked" if l == 1 => Mode::Masked,
        "aggregate" => Mode::Standard,
        "fold" => Mode::Fold,
        "masked_fold" => Mode::MaskedFold,
        _ => return Err("invalid mode or L".into()),
    };
    validate_shape(n, q, l, mode)?;
    if runs == 0 {
        return Err("runs must be positive".into());
    }
    let end = warmup.checked_add(runs).ok_or("run count overflow")?;
    let mut rng = StdRng::seed_from_u64(seed);
    let (crs, setup) = timed(|| CRS::generate(n, &mut rng));
    let crs = crs?;
    let (rows, generate) = timed(|| generate_rows(&crs, q, l, mode, &mut rng));
    let (rows, secrets) = rows?;
    let (aux, prepare) = timed(|| Prepared::new(&crs, &rows, mode));
    let aux = aux?;
    writeln!(out, "{HEADER}")?;
    for i in 0..end {
        let x = trial(name, &aux, &secrets, &mut rng)?;
        if i >= warmup {
            let k = i - warmup + 1;
            writeln!(
                out,
                "{name},{n},{q},{l},{seed},{k},{setup},{generate},{prepare},{},{},{},{},{},{},true",
                x.prove, x.verify, x.full, x.proof_bytes, x.output_bytes, x.pairings
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_modes_output_validated_trials() {
        for name in ["single", "masked", "aggregate", "fold", "masked_fold"] {
            let mut out = Vec::new();
            sample(
                Group {
                    name,
                    n: 6,
                    q: 2,
                    l: 1,
                    seed: 77,
                    runs: 2,
                    warmup: 1,
                },
                &mut out,
            )
            .unwrap();
            let text = String::from_utf8(out).unwrap();
            assert_eq!(text.lines().count(), 3);
            let end = if name.ends_with("fold") {
                ",656,48,8,true"
            } else {
                ",368,0,4,true"
            };
            for (i, row) in text.lines().skip(1).enumerate() {
                assert!(row.starts_with(&format!("{name},6,2,1,77,{},", i + 1)));
                assert!(row.ends_with(end));
            }
        }
    }
}
