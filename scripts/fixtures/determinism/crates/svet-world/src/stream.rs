//! Seeded: one finding, the `.keys()` on line 15. The rest is silent: a chain sorted after it is
//! collected, an order-free count, a map on a fixed hasher, a site carrying the marker, and a
//! local that shadows the field's name with a `Vec`.

use std::collections::{HashMap, HashSet};
use std::hash::BuildHasherDefault;

pub struct Resident {
    pub chunks: HashMap<[i32; 3], u32>,
    pub fixed: HashSet<[i32; 3], BuildHasherDefault<Fixed>>,
}

impl Resident {
    pub fn first(&self) -> Option<[i32; 3]> {
        self.chunks.keys().next().copied()
    }

    pub fn sorted(&self) -> Vec<[i32; 3]> {
        let mut v: Vec<_> = self.chunks.keys().copied().collect();
        v.sort_unstable();
        v
    }

    pub fn loaded(&self) -> usize {
        self.chunks.values().filter(|&&n| n > 0).count()
    }

    pub fn any_fixed(&self) -> Option<[i32; 3]> {
        self.fixed.iter().next().copied()
    }

    pub fn drop_all(&mut self) -> usize {
        // Every entry goes; the caller reads only how many.
        // determinism: hash order not read
        self.chunks.drain().map(|(_, n)| n as usize).fold(0, |a, n| a + n)
    }

    pub fn shadowed() -> Option<u32> {
        let chunks: Vec<u32> = vec![1, 2];
        chunks.iter().next().copied()
    }
}

#[derive(Default)]
pub struct Fixed(u64);

impl std::hash::Hasher for Fixed {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = self.0.rotate_left(5) ^ u64::from(b);
        }
    }
}
