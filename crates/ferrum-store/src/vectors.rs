use ferrum_types::FerrumError;

/// Encodes validated finite floats as little-endian IEEE 754 bytes.
pub fn encode_vector(values: &[f32]) -> Result<Vec<u8>, FerrumError> {
    if values.is_empty() {
        return Err(FerrumError::IndexCorrupt("cannot encode empty vector".into()));
    }
    let byte_len = values
        .len()
        .checked_mul(4)
        .ok_or_else(|| FerrumError::IndexCorrupt("vector byte length overflow".into()))?;
    let mut bytes = Vec::with_capacity(byte_len);
    for &x in values {
        if !x.is_finite() {
            return Err(FerrumError::IndexCorrupt(
                "cannot encode non-finite float".into(),
            ));
        }
        bytes.extend_from_slice(&x.to_le_bytes());
    }
    Ok(bytes)
}

/// Decodes little-endian f32 bytes after verifying exact dimension byte length and finiteness.
pub fn decode_vector(bytes: &[u8], expected_dims: usize) -> Result<Vec<f32>, FerrumError> {
    let expected_bytes = expected_dims
        .checked_mul(4)
        .ok_or_else(|| FerrumError::IndexCorrupt("dimension overflow".into()))?;
    if bytes.len() != expected_bytes {
        return Err(FerrumError::IndexCorrupt(format!(
            "vector blob length {} != expected {} ({} dims)",
            bytes.len(),
            expected_bytes,
            expected_dims
        )));
    }
    let mut out = Vec::with_capacity(expected_dims);
    let mut sq = 0.0_f64;
    let (chunks, _) = bytes.as_chunks::<4>();
    for &arr in chunks {
        let v = f32::from_le_bytes(arr);
        if !v.is_finite() {
            return Err(FerrumError::IndexCorrupt(
                "non-finite float in stored vector blob".into(),
            ));
        }
        sq += f64::from(v) * f64::from(v);
        out.push(v);
    }
    if sq == 0.0 {
        return Err(FerrumError::IndexCorrupt(
            "zero-norm vector in stored blob".into(),
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blob_roundtrip_and_invalid_rejection() {
        let v = vec![0.6_f32, 0.8, 0.0, -0.5];
        let encoded = encode_vector(&v).unwrap();
        assert_eq!(encoded.len(), 16);
        let decoded = decode_vector(&encoded, 4).unwrap();
        assert_eq!(decoded, v);

        assert!(matches!(
            decode_vector(&encoded, 3),
            Err(FerrumError::IndexCorrupt(_))
        ));
        assert!(matches!(
            encode_vector(&[f32::NAN, 1.0]),
            Err(FerrumError::IndexCorrupt(_))
        ));
        let zeros = vec![0_u8; 16];
        assert!(matches!(
            decode_vector(&zeros, 4),
            Err(FerrumError::IndexCorrupt(_))
        ));
    }
}
