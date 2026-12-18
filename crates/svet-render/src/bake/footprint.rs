//! The near chunks' light footprint (ADR-0104): the chunks their bakes wait for, and how many
//! of them a streamed world still owes. Pure CPU.

use super::*;

/// The chunks within a light reach of `lr` chunks ([`in_reach`]) of some chunk of `near`, each
/// once, ascending: the light footprint a near set's bakes wait for. Around a Chebyshev box of
/// radius `h` it is `svet_world::stream::Footprint { half: h, reach: lr }`'s chunks (ADR-0104),
/// 2 033 at `h` 2 and `lr` 4.
pub(crate) fn reach_footprint(near: &[ChunkCoord], lr: i32) -> Vec<ChunkCoord> {
    let offsets: Vec<[i32; 3]> = reach_offsets(lr).collect();
    let mut out: Vec<ChunkCoord> = near
        .iter()
        .flat_map(|n| {
            offsets
                .iter()
                .map(move |o| ChunkCoord([0, 1, 2].map(|k| n.0[k] + o[k])))
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The chunks of `footprint` a streamed world does not hold full yet (`resident`, or `tracked`
/// when `resident` is [`ResidentFn::tracked`]); 0 for a bounded world (`None`), whose mirror
/// holds every chunk it has.
pub(crate) fn reach_owed_with(
    footprint: &[ChunkCoord],
    resident: Option<&ResidentFn>,
    tracked: impl Fn(ChunkCoord) -> bool,
) -> usize {
    resident.map_or(0, |r| {
        if r.is_tracked() {
            footprint.iter().filter(|&&c| !tracked(c)).count()
        } else {
            footprint.iter().filter(|&&c| !r.holds(c)).count()
        }
    })
}

/// The chunks of `footprint` a streamed world does not hold full yet (`resident`); 0 for a
/// bounded world (`None`), whose mirror holds every chunk it has.
#[cfg(test)]
pub(crate) fn reach_owed(footprint: &[ChunkCoord], resident: Option<&ResidentFn>) -> usize {
    reach_owed_with(footprint, resident, |_| false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The footprint from `in_reach` around a Chebyshev box is svet-world's `Footprint`
    /// `{ half, reach }`, chunk for chunk; `{ 2, 4 }` holds 2 033 and `{ 1, 4 }` 1 191.
    #[test]
    fn the_reach_footprint_is_the_streamers_footprint() {
        for half in 0..=2 {
            for lr in 1..=4 {
                let near: Vec<ChunkCoord> = (-half..=half)
                    .flat_map(|x| {
                        (-half..=half).flat_map(move |y| (-half..=half).map(move |z| [x, y, z]))
                    })
                    .map(ChunkCoord)
                    .collect();
                let got = reach_footprint(&near, lr);
                let f = svet_world::stream::Footprint { half, reach: lr };
                let r = half + lr + 1;
                let mut want: Vec<ChunkCoord> = (-r..=r)
                    .flat_map(|x| (-r..=r).flat_map(move |y| (-r..=r).map(move |z| [x, y, z])))
                    .filter(|&o| f.contains(o))
                    .map(ChunkCoord)
                    .collect();
                want.sort_unstable();
                assert_eq!(got, want, "half {half}, reach {lr}");
                match (half, lr) {
                    (2, 4) => assert_eq!(got.len(), 2033),
                    (1, 4) => assert_eq!(got.len(), 1191),
                    _ => {}
                }
            }
        }
    }

    /// The footprint `{ 2, 4 }` owes all 2 033 chunks with nothing resident, 48 with the ball of
    /// d2 up to 76 resident (2 801 chunks; the 48 at d2 77 are left), 0 with d2 up to 77; a
    /// bounded world owes none.
    #[test]
    fn the_owed_count_is_the_footprint_not_resident() {
        let near: Vec<ChunkCoord> = (-2..=2)
            .flat_map(|x| (-2..=2).flat_map(move |y| (-2..=2).map(move |z| [x, y, z])))
            .map(ChunkCoord)
            .collect();
        let fp = reach_footprint(&near, 4);
        let ball = |d2: i64| {
            ResidentFn::of_rule(move |c: ChunkCoord| {
                c.0.iter().map(|&v| i64::from(v).pow(2)).sum::<i64>() <= d2
            })
        };
        let ball_76 = (-9..=9i64)
            .flat_map(|x| {
                (-9..=9i64).flat_map(move |y| (-9..=9i64).map(move |z| x * x + y * y + z * z))
            })
            .filter(|&d| d <= 76)
            .count();
        assert_eq!(ball_76, 2801);
        assert_eq!(reach_owed(&fp, Some(&ResidentFn::of_rule(|_| false))), 2033);
        assert_eq!(reach_owed(&fp, Some(&ball(76))), 48);
        assert_eq!(reach_owed(&fp, Some(&ball(77))), 0);
        assert_eq!(reach_owed(&fp, None), 0);
    }
}
