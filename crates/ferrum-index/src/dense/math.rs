use ferrum_types::FerrumError;

/// Exact cosine similarity with f64 accumulation, finiteness validation, and zero-norm rejection.
pub fn cosine(a: &[f32], b: &[f32]) -> Option<f32> {
    if a.len() != b.len() || a.is_empty() {
        return None;
    }
    let (mut ab, mut aa, mut bb) = (0.0_f64, 0.0_f64, 0.0_f64);
    for (&x, &y) in a.iter().zip(b) {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let x = f64::from(x);
        let y = f64::from(y);
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    if aa == 0.0 || bb == 0.0 {
        return None;
    }
    Some((ab / (aa.sqrt() * bb.sqrt())).clamp(-1.0, 1.0) as f32)
}

/// Fast dot product for pre-validated unit L2 vectors.
#[inline]
pub fn dot_normalized(a: &[f32], b: &[f32]) -> f32 {
    let mut sum = 0.0_f64;
    for (&x, &y) in a.iter().zip(b) {
        sum += f64::from(x) * f64::from(y);
    }
    sum.clamp(-1.0, 1.0) as f32
}

/// Validates finiteness and non-zero norm, returning a unit-length L2 normalized vector.
pub fn normalize_l2(values: &[f32]) -> Result<Vec<f32>, FerrumError> {
    if values.is_empty() {
        return Err(FerrumError::IndexCorrupt("empty vector".into()));
    }
    let mut sq = 0.0_f64;
    for &x in values {
        if !x.is_finite() {
            return Err(FerrumError::ProviderInvalidResponse(
                "non-finite value in embedding vector".into(),
            ));
        }
        let xf = f64::from(x);
        sq += xf * xf;
    }
    if sq == 0.0 {
        return Err(FerrumError::ProviderInvalidResponse(
            "zero-norm embedding vector".into(),
        ));
    }
    let inv = 1.0 / sq.sqrt();
    Ok(values.iter().map(|&x| (f64::from(x) * inv) as f32).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_cosine_values() {
        assert!((cosine(&[1.0, 2.0, 3.0], &[1.0, 2.0, 3.0]).unwrap() - 1.0).abs() < 1e-6);
        assert!((cosine(&[1.0, 2.0, 3.0], &[3.0, 2.0, 1.0]).unwrap() - (10.0 / 14.0)).abs() < 1e-6);
        assert!((cosine(&[1.0, 2.0, 3.0], &[-1.0, -2.0, -3.0]).unwrap() + 1.0).abs() < 1e-6);
        assert!((cosine(&[1.0, 0.0], &[0.0, 1.0]).unwrap()).abs() < 1e-6);
    }

    #[test]
    fn rejects_invalid_inputs() {
        assert!(cosine(&[], &[]).is_none());
        assert!(cosine(&[1.0], &[1.0, 2.0]).is_none());
        assert!(cosine(&[0.0, 0.0], &[1.0, 0.0]).is_none());
        assert!(cosine(&[f32::NAN, 1.0], &[1.0, 1.0]).is_none());
        assert!(cosine(&[f32::INFINITY, 1.0], &[1.0, 1.0]).is_none());
    }
}
