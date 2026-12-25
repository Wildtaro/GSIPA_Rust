//! Structured message generation and offline acceptance, Eqs. (2)–(5) and (32a)–(32d).
//!
//! A message contains public encodings only. Generate once, then call
//! [Prepared::new] before proving or verifying. Both procedures share the same
//! ordered index sets, including any shifted and masked lifts.
use crate::{
    bilinear::*,
    crs::{check_capacity, CRS},
    error::Error,
};
use ark_serialize::CanonicalSerialize;
use rand::Rng;
use sha3::{Digest, Sha3_256};
use std::{collections::HashMap, thread};

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Standard = 0,
    Masked = 1,
    Fold = 2,
    MaskedFold = 3,
}

impl Mode {
    pub fn is_masked(self) -> bool {
        matches!(self, Self::Masked | Self::MaskedFold)
    }
    pub fn is_fold(self) -> bool {
        matches!(self, Self::Fold | Self::MaskedFold)
    }
}

#[derive(Clone, Debug)]
pub struct Message {
    pub m0: G1,
    pub m1: G1,
    /// Tags in increasing order of CRS power, with duplicate indices removed.
    pub tags: Vec<G1>,
    pub u: G1,
    /// Only present for the two masked modes (Appendix A.6).
    pub v: Option<G1>,
}

#[derive(Clone, Debug)]
pub struct MessagePackage {
    pub messages: Vec<Message>,
    /// Row carrier, checked against the sum of m1 in Eq. (5).
    pub ca: G1,
}

fn capacity_error(detail: &str) -> Error {
    Error::CapacityExceeded {
        detail: detail.to_owned(),
    }
}

/// Check the draft's size constraints before indexing or allocating the matrix.
pub fn validate_shape(n: usize, q: usize, l: usize, mode: Mode) -> Result<(), Error> {
    check_capacity(n)?;
    if q == 0 || q > n || l == 0 {
        return Err(capacity_error("require 1 <= q <= N and L >= 1"));
    }
    if mode.is_masked() && n < 3 {
        return Err(capacity_error("masked outputs require N >= 3"));
    }
    if mode.is_fold() {
        // Eq. (32a), factored to avoid overflowing L(q+1)+q+1.
        if l >= n / (q + 1) {
            return Err(capacity_error("folding requires (L+1)(q+1) <= N"));
        }
    }
    if l.checked_mul(q)
        .and_then(|s| s.checked_mul(q + 2))
        .is_none()
    {
        return Err(capacity_error("message matrix size overflows usize"));
    }
    Ok(())
}

/// Natural ordering of the required powers. All formula indices start at one.
fn tag_powers(n: usize, q: usize, l: usize, mode: Mode) -> Vec<Vec<usize>> {
    (1..=q)
        .map(|j| {
            let mut powers: Vec<_> = (1..=q).filter(|&i| i != j).map(|i| n + 1 - i + j).collect();
            if mode.is_fold() {
                for ell in 1..=l {
                    let tau = 1 + ell * (q + 1);
                    powers.push(j + tau);
                    powers.push(n + tau + j);
                }
                // In Eq. (32d) every off-diagonal difference tau_u - tau_ell
                // equals +/-d(q+1). Enumerate each shift only once.
                for d in 1..l {
                    let delta = d * (q + 1);
                    powers.push(n + 1 + j - delta);
                    powers.push(n + 1 + j + delta);
                }
                powers.push(2 * n - q + j);
            }
            powers.sort_unstable();
            powers.dedup();
            debug_assert!(powers.iter().all(|&k| k <= 2 * n && k != n + 1));
            powers
        })
        .collect()
}

/// The second component is private data held only by the message generator.
pub type GeneratedRows = (Vec<MessagePackage>, Vec<Vec<Fr>>);

/// Generate public rows and separate local exponents, without charging Eq. (4).
pub fn generate_rows<R: Rng>(
    crs: &CRS,
    q: usize,
    l: usize,
    mode: Mode,
    rng: &mut R,
) -> Result<GeneratedRows, Error> {
    let n = crs.n();
    validate_shape(n, q, l, mode)?;
    let powers = tag_powers(n, q, l, mode);
    let mut rows = Vec::new();
    let mut secrets = Vec::new();
    rows.try_reserve_exact(l)
        .map_err(|_| capacity_error("cannot allocate public rows"))?;
    secrets
        .try_reserve_exact(l)
        .map_err(|_| capacity_error("cannot allocate private rows"))?;
    for _ in 0..l {
        let mut messages = Vec::with_capacity(q);
        let mut scalars = Vec::with_capacity(q);
        let mut ca = G1::default();
        for (j, tags) in powers.iter().enumerate() {
            let a = Fr::rand(rng);
            let lift = |k| *crs.g1_power(k).expect("validated CRS index") * a;
            let m1 = lift(j + 1);
            messages.push(Message {
                m0: lift(0),
                m1,
                tags: tags.iter().copied().map(lift).collect(),
                u: lift(2 * n),
                v: mode.is_masked().then(|| lift(2 * n - 1)),
            });
            ca += m1;
            scalars.push(a);
        }
        rows.push(MessagePackage { messages, ca });
        secrets.push(scalars);
    }
    Ok((rows, secrets))
}

/// Eq. (4) uses direct checks for every position, power, U and optional V.
/// The shape and exact lengths have already been checked for all coordinates.
fn check_lifts(crs: &CRS, rows: &[MessagePackage], powers: &[Vec<usize>]) -> Result<(), Error> {
    let q = powers.len();
    let count = q * rows.len();
    let tags_per_row = powers.iter().map(Vec::len).sum::<usize>();
    let workers = if tags_per_row.saturating_mul(rows.len()) >= 128 {
        thread::available_parallelism()
            .map_or(1, usize::from)
            .min(6)
            .min(count)
    } else {
        1
    };
    let p_hat = g2_generator();
    let check_stride = |offset: usize| -> Result<(), Error> {
        for idx in (offset..count).step_by(workers) {
            let j = idx % q;
            let msg = &rows[idx / q].messages[j];
            let check = |value: &G1, k: usize| {
                let b_hat = crs.g2_power(k).expect("validated power");
                if pairing(value, &p_hat) != pairing(&msg.m0, b_hat) {
                    return Err(Error::MessageVerificationFailed { position: j + 1 });
                }
                Ok(())
            };
            check(&msg.m1, j + 1)?;
            for (point, &k) in msg.tags.iter().zip(&powers[j]) {
                check(point, k)?;
            }
            check(&msg.u, 2 * crs.n())?;
            if let Some(v) = &msg.v {
                check(v, 2 * crs.n() - 1)?;
            }
        }
        Ok(())
    };
    if workers == 1 {
        return check_stride(0);
    }
    // Only the offline phase is parallel. The calling thread is one worker.
    thread::scope(|scope| {
        let handles: Vec<_> = (1..workers)
            .map(|i| scope.spawn(move || check_stride(i)))
            .collect();
        check_stride(0)?;
        for handle in handles {
            handle
                .join()
                .expect("message verification worker panicked")?;
        }
        Ok(())
    })
}

/// An immutable view of an accepted ordered matrix. The data it references
/// cannot be changed while this object is used for online protocol calls.
#[derive(Debug)]
pub struct Prepared<'a> {
    crs: &'a CRS,
    rows: &'a [MessagePackage],
    mode: Mode,
    offsets: Vec<HashMap<usize, usize>>,
    digest: [u8; 32],
    df: Option<G1>,
}

impl<'a> Prepared<'a> {
    /// Verify the full public input once and cache its canonical digest,
    /// the tag offsets and (for folding) the public carrier D_F of Eq. (32b).
    pub fn new(crs: &'a CRS, rows: &'a [MessagePackage], mode: Mode) -> Result<Self, Error> {
        let n = crs.n();
        let q = rows.first().map_or(0, |row| row.messages.len());
        let l = rows.len();
        validate_shape(n, q, l, mode)?;
        let powers = tag_powers(n, q, l, mode);
        for row in rows {
            if row.messages.len() != q {
                return Err(Error::DimensionMismatch {
                    expected: q,
                    got: row.messages.len(),
                });
            }
            for (msg, indices) in row.messages.iter().zip(&powers) {
                if msg.tags.len() != indices.len() {
                    return Err(Error::DimensionMismatch {
                        expected: indices.len(),
                        got: msg.tags.len(),
                    });
                }
                if msg.v.is_some() != mode.is_masked() {
                    return Err(Error::InvalidMode);
                }
            }
            if row.ca != row.messages.iter().map(|m| m.m1).sum::<G1>() {
                return Err(Error::MessageVerificationFailed { position: 0 });
            }
        }
        check_lifts(crs, rows, &powers)?;
        let offsets: Vec<HashMap<usize, usize>> = powers
            .into_iter()
            .map(|keys| keys.into_iter().enumerate().map(|(i, k)| (k, i)).collect())
            .collect();

        // The dimensions and mode determine every tag count and lift position.
        // Row carriers and D_F are derived values, not additional input fields.
        let mut hash = Sha3_256::new();
        hash.update(b"HGSIPA/aux/v1");
        hash.update(crs.id());
        hash.update([mode as u8]);
        hash.update((q as u64).to_le_bytes());
        hash.update((l as u64).to_le_bytes());
        let mut df = mode.is_fold().then(|| *crs.g1_power(1).expect("B1"));
        for (r, row) in rows.iter().enumerate() {
            for (j, msg) in row.messages.iter().enumerate() {
                for point in [&msg.m0, &msg.m1]
                    .into_iter()
                    .chain(&msg.tags)
                    .chain([&msg.u])
                    .chain(&msg.v)
                {
                    point
                        .serialize_compressed(&mut hash)
                        .expect("in-memory digest");
                }
                if let Some(acc) = &mut df {
                    let tau = 1 + (r + 1) * (q + 1);
                    *acc += msg.tags[offsets[j][&(j + 1 + tau)]];
                }
            }
        }
        Ok(Self {
            crs,
            rows,
            mode,
            offsets,
            digest: hash.finalize().into(),
            df,
        })
    }
    pub fn crs(&self) -> &'a CRS {
        self.crs
    }
    pub fn rows(&self) -> &'a [MessagePackage] {
        self.rows
    }
    pub fn mode(&self) -> Mode {
        self.mode
    }
    pub fn q(&self) -> usize {
        self.offsets.len()
    }
    pub fn l(&self) -> usize {
        self.rows.len()
    }
    pub fn digest(&self) -> &[u8; 32] {
        &self.digest
    }
    pub fn df(&self) -> Option<G1> {
        self.df
    }

    /// Indices row and j are zero-based. k is the actual CRS power.
    /// Panics if the protocol requests a tag outside the verified index set.
    pub fn tag(&self, row: usize, j: usize, k: usize) -> G1 {
        self.rows[row].messages[j].tags[self.offsets[j][&k]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{rngs::StdRng, SeedableRng};
    use std::collections::BTreeSet;

    #[test]
    fn shape_contract() {
        for (n, q, l, mode) in [
            (2, 1, 1, Mode::Standard),
            (2, 2, 2, Mode::Standard),
            (3, 3, 1, Mode::Masked),
            (4, 1, 1, Mode::Fold),
            (15, 2, 4, Mode::MaskedFold),
        ] {
            validate_shape(n, q, l, mode).unwrap();
        }
        for (n, q, l, mode) in [
            (1, 1, 1, Mode::Standard),
            (2, 0, 1, Mode::Standard),
            (2, 3, 1, Mode::Standard),
            (2, 1, 0, Mode::Standard),
            (2, 1, 1, Mode::Masked),
            (3, 1, 1, Mode::Fold),
            (14, 2, 4, Mode::MaskedFold),
            (8, 3, usize::MAX, Mode::Fold),
            (8, 3, usize::MAX, Mode::Standard),
        ] {
            assert!(validate_shape(n, q, l, mode).is_err());
        }
    }

    #[test]
    fn example_tag_indices() {
        assert_eq!(tag_powers(8, 5, 1, Mode::Standard)[2], vec![7, 8, 10, 11]);
        assert_eq!(tag_powers(4, 1, 1, Mode::Fold)[0], vec![4, 8]);
    }

    #[test]
    fn ordinary_and_masked_coordinates() {
        let mut rng = StdRng::seed_from_u64(41);
        for (n, q, l, mode) in [
            (2, 1, 1, Mode::Standard),
            (2, 2, 2, Mode::Standard),
            (3, 3, 1, Mode::Masked),
            (9, 2, 2, Mode::MaskedFold),
        ] {
            let crs = CRS::generate(n, &mut rng).unwrap();
            let (rows, local) = generate_rows(&crs, q, l, mode, &mut rng).unwrap();
            let accepted = Prepared::new(&crs, &rows, mode).unwrap();
            assert_eq!((accepted.q(), accepted.l(), accepted.mode()), (q, l, mode));
            assert_eq!(accepted.df().is_some(), mode.is_fold());
            for (r, row) in rows.iter().enumerate() {
                let mut ca = G1::default();
                for (j, msg) in row.messages.iter().enumerate() {
                    let a = local[r][j];
                    let lift = |k| *crs.g1_power(k).unwrap() * a;
                    assert_eq!(msg.m0, g1_generator() * a);
                    assert_eq!(msg.m1, lift(j + 1));
                    assert_eq!(msg.u, lift(2 * n));
                    assert_eq!(msg.v, mode.is_masked().then(|| lift(2 * n - 1)));
                    if !mode.is_fold() {
                        assert_eq!(msg.tags.len(), q - 1);
                    }
                    ca += lift(j + 1);
                }
                assert_eq!(ca, row.ca);
            }
        }
    }

    #[test]
    fn fold_accepts_30_rows_and_562_tag_positions() {
        let mut rng = StdRng::seed_from_u64(42);
        let mut counts = (0, 0);
        for (l, q) in [(1, 1), (1, 2), (2, 1), (2, 2), (2, 4), (3, 3), (4, 2)] {
            for extra in [0, 2] {
                let n = (l + 1) * (q + 1) + extra;
                let crs = CRS::generate(n, &mut rng).unwrap();
                let (rows, local) = generate_rows(&crs, q, l, Mode::Fold, &mut rng).unwrap();
                let accepted = Prepared::new(&crs, &rows, Mode::Fold).unwrap();
                let mut df = *crs.g1_power(1).unwrap();
                let shifts: Vec<_> = (1..=l).map(|r| 1 + r * (q + 1)).collect();
                for (r, row) in rows.iter().enumerate() {
                    counts.0 += 1;
                    for (i, msg) in row.messages.iter().enumerate() {
                        let j = i + 1;
                        // Independent expansion using every ordered pair of rows in (32d).
                        let mut keys: BTreeSet<_> =
                            (1..=q).filter(|&k| j != k).map(|k| n + 1 - k + j).collect();
                        keys.insert(2 * n - q + j);
                        for &s in &shifts {
                            keys.insert(j + s);
                            keys.insert(n + j + s);
                            for &t in &shifts {
                                if s != t {
                                    keys.insert(n + 1 + j + s - t);
                                }
                            }
                        }
                        counts.1 += keys.len();
                        assert_eq!(msg.tags.len(), keys.len());
                        for (point, k) in msg.tags.iter().zip(keys) {
                            assert_eq!(accepted.tag(r, i, k), *point);
                            assert_eq!(*point, *crs.g1_power(k).unwrap() * local[r][i]);
                        }
                        df += *crs.g1_power(j + shifts[r]).unwrap() * local[r][i];
                    }
                }
                assert_eq!(accepted.df(), Some(df));
            }
        }
        assert_eq!(counts, (30, 562));
    }

    #[test]
    fn canonical_digest_uses_all_ordered_fields() {
        let mut rng = StdRng::seed_from_u64(43);
        let crs = CRS::generate(9, &mut rng).unwrap();
        let (mut rows, _) = generate_rows(&crs, 2, 2, Mode::MaskedFold, &mut rng).unwrap();
        let mut bytes = b"HGSIPA/aux/v1".to_vec();
        bytes.extend_from_slice(crs.id());
        bytes.push(3);
        bytes.extend_from_slice(&2_u64.to_le_bytes());
        bytes.extend_from_slice(&2_u64.to_le_bytes());
        for row in &rows {
            for m in &row.messages {
                m.m0.serialize_compressed(&mut bytes).unwrap();
                m.m1.serialize_compressed(&mut bytes).unwrap();
                for tag in &m.tags {
                    tag.serialize_compressed(&mut bytes).unwrap();
                }
                m.u.serialize_compressed(&mut bytes).unwrap();
                m.v.unwrap().serialize_compressed(&mut bytes).unwrap();
            }
        }
        let digest = *Prepared::new(&crs, &rows, Mode::MaskedFold)
            .unwrap()
            .digest();
        assert_eq!(digest, <[u8; 32]>::from(Sha3_256::digest(bytes)));
        rows.reverse();
        let reordered = Prepared::new(&crs, &rows, Mode::MaskedFold).unwrap();
        assert_ne!(&digest, reordered.digest());
    }

    #[test]
    fn parallel_preprocessing_preserves_public_rows() {
        let mut rng = StdRng::seed_from_u64(44);
        let crs = CRS::generate(12, &mut rng).unwrap();
        let (rows, _) = generate_rows(&crs, 12, 1, Mode::Standard, &mut rng).unwrap();
        let accepted = Prepared::new(&crs, &rows, Mode::Standard).unwrap();
        assert!(std::ptr::eq(accepted.rows(), rows.as_slice()));
        assert_eq!(
            accepted.rows()[0]
                .messages
                .iter()
                .map(|m| m.tags.len())
                .sum::<usize>(),
            132
        );
    }
}
