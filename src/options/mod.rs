// Lane placement options (Random, Mirror, etc.)

use crate::bms::style::PlayStyle;
use rand::seq::SliceRandom;
use rand::Rng;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaneOption {
    Off,
    Mirror,
    Random,
    Rotate,
    Cross,
    CrossRotate,
    Split,
    OddEven,
    Spread,
}

pub fn generate_lane_permutation<R: Rng>(n: usize, option: LaneOption, rng: &mut R) -> Vec<usize> {
    if n <= 1 {
        return (1..=n).collect();
    }

    match option {
        LaneOption::Off => (1..=n).collect(),
        LaneOption::Mirror => (1..=n).rev().collect(),
        LaneOption::Random => {
            let mut v: Vec<usize> = (1..=n).collect();
            v.shuffle(rng);
            v
        }
        LaneOption::Rotate => {
            let mut v: Vec<usize> = (1..=n).collect();
            let r = rng.gen_range(1..n);
            v.rotate_left(r);
            if rng.gen_bool(0.5) {
                v.reverse();
            }
            v
        }
        LaneOption::Cross => {
            let mut v: Vec<usize> = (1..=n).collect();
            let s = rng.gen_range(0..n);
            let num_swaps = (n - 1) / 2;
            for i in 0..num_swaps {
                let idx1 = (s + 1 + 2 * i) % n;
                let idx2 = (s + 2 + 2 * i) % n;
                v.swap(idx1, idx2);
            }
            if rng.gen_bool(0.5) {
                v.reverse();
            }
            v
        }
        LaneOption::CrossRotate => {
            // Cross
            let mut v: Vec<usize> = (1..=n).collect();
            let s = rng.gen_range(0..n);
            let num_swaps = (n - 1) / 2;
            for i in 0..num_swaps {
                let idx1 = (s + 1 + 2 * i) % n;
                let idx2 = (s + 2 + 2 * i) % n;
                v.swap(idx1, idx2);
            }
            // Rotate
            let r = rng.gen_range(1..n);
            v.rotate_left(r);
            if rng.gen_bool(0.5) {
                v.reverse();
            }
            v
        }
        LaneOption::Split => {
            let identity: Vec<usize> = (1..=n).collect();
            let mut g0: Vec<usize> = identity.iter().step_by(2).copied().collect();
            let mut g1: Vec<usize> = identity.iter().skip(1).step_by(2).copied().collect();
            g0.shuffle(rng);
            g1.shuffle(rng);
            let mut v = g0;
            v.extend(g1);
            if rng.gen_bool(0.5) {
                v.reverse();
            }
            v
        }
        LaneOption::OddEven => {
            // For n <= 3, odd/even partitioning can only produce identity or its reverse.
            if n <= 3 {
                return (1..=n).collect();
            }
            let identity: Vec<usize> = (1..=n).collect();
            let rev_identity: Vec<usize> = (1..=n).rev().collect();
            loop {
                let mut g0: Vec<usize> = identity.iter().step_by(2).copied().collect();
                let mut g1: Vec<usize> = identity.iter().skip(1).step_by(2).copied().collect();
                g0.shuffle(rng);
                g1.shuffle(rng);

                let mut v = Vec::with_capacity(n);
                let mut i0 = 0;
                let mut i1 = 0;
                for i in 0..n {
                    if i % 2 == 0 {
                        v.push(g0[i0]);
                        i0 += 1;
                    } else {
                        v.push(g1[i1]);
                        i1 += 1;
                    }
                }
                if v != identity && v != rev_identity {
                    return v;
                }
            }
        }
        LaneOption::Spread => {
            let identity: Vec<usize> = (1..=n).collect();
            let s = rng.gen_range(0..n);
            let n0 = (n + 1) / 2;
            let n1 = n / 2;

            let mut g0 = Vec::with_capacity(n0);
            for i in 0..n0 {
                g0.push(identity[(s + i) % n]);
            }
            let mut g1 = Vec::with_capacity(n1);
            for i in 0..n1 {
                g1.push(identity[(s + n0 + i) % n]);
            }
            g0.shuffle(rng);
            g1.shuffle(rng);

            let mut v = Vec::with_capacity(n);
            let mut i0 = 0;
            let mut i1 = 0;
            for i in 0..n {
                if i % 2 == 0 {
                    v.push(g0[i0]);
                    i0 += 1;
                } else {
                    v.push(g1[i1]);
                    i1 += 1;
                }
            }
            v
        }
    }
}

pub struct LaneRemapper {
    // lane_map[orig_lane] = target_lane
    map: [usize; 20],
}

impl LaneRemapper {
    pub fn new<R: Rng>(
        style: PlayStyle,
        opt_1p: LaneOption,
        opt_2p: LaneOption,
        flip: bool,
        rng: &mut R,
    ) -> Self {
        let mut map = [0usize; 20];
        for i in 0..20 {
            map[i] = i;
        }

        let key_n = match style {
            PlayStyle::Style5Key => 5,
            PlayStyle::Style7Key => 7,
            PlayStyle::Style9ButtonStandard | PlayStyle::Style9ButtonBme => 9,
            PlayStyle::Style10Key => 5,
            PlayStyle::Style14Key => 7,
        };

        let is_double = style.is_double();

        let perm_1p = generate_lane_permutation(key_n, opt_1p, rng);
        let perm_2p = if is_double {
            generate_lane_permutation(key_n, opt_2p, rng)
        } else {
            generate_lane_permutation(key_n, LaneOption::Off, rng)
        };

        if !is_double {
            // Single side: perm_1p maps original key perm_1p[i] to key (i + 1)
            for (dest_idx, &orig_key) in perm_1p.iter().enumerate() {
                let dest_lane = dest_idx + 1;
                map[orig_key] = dest_lane;
            }
        } else {
            // Double style (10K or 14K)
            if !flip {
                for (dest_idx, &orig_key) in perm_1p.iter().enumerate() {
                    let dest_lane = dest_idx + 1;
                    map[orig_key] = dest_lane;
                }
                for (dest_idx, &orig_key) in perm_2p.iter().enumerate() {
                    let dest_lane = 10 + dest_idx + 1;
                    map[10 + orig_key] = dest_lane;
                }
            } else {
                // Flip swaps 1P and 2P sides and scratches
                // 1P option applies to 2P lanes, 2P option applies to 1P lanes
                for (dest_idx, &orig_key) in perm_2p.iter().enumerate() {
                    let dest_lane = dest_idx + 1; // 1P destination
                    map[10 + orig_key] = dest_lane;
                }
                for (dest_idx, &orig_key) in perm_1p.iter().enumerate() {
                    let dest_lane = 10 + dest_idx + 1; // 2P destination
                    map[orig_key] = dest_lane;
                }
                // Scratches 0 and 10 swap
                map[0] = 10;
                map[10] = 0;
            }
        }

        Self { map }
    }

    pub fn remap(&self, lane: usize) -> usize {
        if lane < 20 {
            self.map[lane]
        } else {
            lane
        }
    }
}
