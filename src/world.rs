//! The world model. For v1 a world is just an id, a seed and a square size.

use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_SIZE: u32 = 32;

#[derive(Clone, Debug, PartialEq)]
pub struct World {
    pub id: u32,
    pub seed: u64,
    pub size: u32,
}

impl World {
    pub fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        let seed = splitmix64(nanos);
        Self {
            id: (seed >> 32) as u32,
            seed,
            size: DEFAULT_SIZE,
        }
    }

    pub fn id_string(&self) -> String {
        format!("{:08X}", self.id)
    }
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}
