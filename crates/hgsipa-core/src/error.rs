/// Error types for HGSIPA operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Index out of range.
    IndexOutOfRange { idx: usize, max: usize },
    /// CRS hole accessed (the missing monomial at N+1).
    HoleAccessed,
    /// Message verification failed.
    MessageVerificationFailed { position: usize },
    /// Dimension mismatch between message count and q.
    DimensionMismatch { expected: usize, got: usize },
    /// Capacity exceeded (q > N or L too large for spacing).
    CapacityExceeded { detail: String },
    /// Operation does not match the prepared mode.
    InvalidMode,
    /// Proof verification failed.
    VerificationFailed,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::IndexOutOfRange { idx, max } => {
                write!(f, "index {} out of range [0, {}]", idx, max)
            }
            Error::HoleAccessed => write!(f, "accessed the CRS hole at N+1"),
            Error::MessageVerificationFailed { position } => {
                write!(f, "message at position {} failed verification", position)
            }
            Error::DimensionMismatch { expected, got } => {
                write!(f, "expected {} elements, got {}", expected, got)
            }
            Error::CapacityExceeded { detail } => {
                write!(f, "capacity exceeded: {}", detail)
            }
            Error::InvalidMode => write!(f, "operation does not match prepared mode"),
            Error::VerificationFailed => write!(f, "proof verification failed"),
        }
    }
}

impl std::error::Error for Error {}
