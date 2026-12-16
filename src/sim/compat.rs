//! Helpers that keep old saves loading as the saved types grow.

use serde::{Deserialize, Deserializer};

/// Reads a fixed-size array from a list of any length: a shorter list (an
/// older save, before another `Category` or `Cargo` was added) is padded with
/// defaults, and a longer one is cut. Use with
/// `#[serde(deserialize_with = "compat::pad")]`.
pub fn pad<'de, D, T, const N: usize>(d: D) -> Result<[T; N], D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default + Copy,
{
    let v: Vec<T> = Vec::deserialize(d)?;
    let mut out = [T::default(); N];
    for (o, x) in out.iter_mut().zip(v) {
        *o = x;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Holder {
        #[serde(deserialize_with = "super::pad")]
        a: [i64; 4],
    }

    #[test]
    fn short_and_long_lists_fit() {
        let h: Holder = serde_json::from_str(r#"{"a":[1,2]}"#).unwrap();
        assert_eq!(h.a, [1, 2, 0, 0]);
        let h: Holder = serde_json::from_str(r#"{"a":[1,2,3,4,5]}"#).unwrap();
        assert_eq!(h.a, [1, 2, 3, 4]);
    }
}
