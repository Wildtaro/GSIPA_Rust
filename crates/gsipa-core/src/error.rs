use std::fmt;

#[derive(Debug)]
pub enum Error {
    InvalidCrs(String),
    InvalidMessage(String),
    InvalidProof(String),
    VerificationFailed(String),
    IndexOutOfBounds { index: usize, bound: usize },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidCrs(msg) => write!(f, "Invalid CRS: {}", msg),
            Error::InvalidMessage(msg) => write!(f, "Invalid message: {}", msg),
            Error::InvalidProof(msg) => write!(f, "Invalid proof: {}", msg),
            Error::VerificationFailed(msg) => write!(f, "Verification failed: {}", msg),
            Error::IndexOutOfBounds { index, bound } => {
                write!(f, "Index {} out of bounds [0, {})", index, bound)
            }
        }
    }
}

impl std::error::Error for Error {}
