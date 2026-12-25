//! Compressed arkworks encoding with exact frame consumption.
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize, SerializationError};

pub fn encode<T: CanonicalSerialize>(value: &T) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(value.compressed_size());
    value.serialize_compressed(&mut bytes).expect("Vec write");
    bytes
}

pub fn decode<T: CanonicalDeserialize>(mut bytes: &[u8]) -> Result<T, SerializationError> {
    let value = T::deserialize_compressed(&mut bytes)?;
    if bytes.is_empty() {
        Ok(value)
    } else {
        Err(SerializationError::InvalidData)
    }
}
