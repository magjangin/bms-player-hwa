// Scroll distance model per spec/08-scroll-model.md

use crate::timing::{BpmStats, TimelineRow};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedLockMode {
    None,
    Max,
    Min,
    MainNotes,
    MainTime,
    RegularSpeed,
}

impl SpeedLockMode {
    pub fn next(&self) -> Self {
        match self {
            SpeedLockMode::None => SpeedLockMode::Max,
            SpeedLockMode::Max => SpeedLockMode::Min,
            SpeedLockMode::Min => SpeedLockMode::MainNotes,
            SpeedLockMode::MainNotes => SpeedLockMode::MainTime,
            SpeedLockMode::MainTime => SpeedLockMode::RegularSpeed,
            SpeedLockMode::RegularSpeed => SpeedLockMode::None,
        }
    }

    pub fn prev(&self) -> Self {
        match self {
            SpeedLockMode::None => SpeedLockMode::RegularSpeed,
            SpeedLockMode::Max => SpeedLockMode::None,
            SpeedLockMode::Min => SpeedLockMode::Max,
            SpeedLockMode::MainNotes => SpeedLockMode::Min,
            SpeedLockMode::MainTime => SpeedLockMode::MainNotes,
            SpeedLockMode::RegularSpeed => SpeedLockMode::MainTime,
        }
    }

    pub fn factor(&self, stats: &BpmStats) -> f64 {
        match self {
            SpeedLockMode::None => 1.0,
            SpeedLockMode::Max => {
                if stats.note_max_bpm > 0.0 {
                    150.0 / stats.note_max_bpm
                } else {
                    1.0
                }
            }
            SpeedLockMode::Min => {
                if stats.note_min_bpm > 0.0 {
                    150.0 / stats.note_min_bpm
                } else {
                    1.0
                }
            }
            SpeedLockMode::MainNotes => {
                if stats.main_bpm_notes > 0.0 {
                    150.0 / stats.main_bpm_notes
                } else {
                    1.0
                }
            }
            SpeedLockMode::MainTime => {
                if stats.main_bpm_time > 0.0 {
                    150.0 / stats.main_bpm_time
                } else {
                    1.0
                }
            }
            SpeedLockMode::RegularSpeed => 1.0,
        }
    }
}

pub struct ScrollCalculator {
    pub high_speed: f64,
    pub lock_mode: SpeedLockMode,
    pub note_timing_offset_ms: f64,
    pub lane_cover_pct: f64, // 0..100
    pub lift_pct: f64,       // 0..50
}

impl Default for ScrollCalculator {
    fn default() -> Self {
        Self {
            high_speed: 1.0,
            lock_mode: SpeedLockMode::None,
            note_timing_offset_ms: 0.0,
            lane_cover_pct: 0.0,
            lift_pct: 0.0,
        }
    }
}

impl ScrollCalculator {
    /// Computes distance D in pixels from judgement line to object at time T
    pub fn compute_distance(
        &self,
        target_time_ms: f64,
        now_ms: f64,
        rows: &[TimelineRow],
        base_bpm: f64,
        stats: &BpmStats,
        first_neg_time: Option<f64>,
    ) -> i32 {
        let h = self.high_speed.max(0.25);
        let n = self.note_timing_offset_ms;

        // Check negative BPM mirror reflection (spec/08 section 3)
        let r = if let Some(neg_t) = first_neg_time {
            if now_ms >= neg_t {
                neg_t - (now_ms - neg_t)
            } else {
                now_ms
            }
        } else {
            now_ms
        };

        if self.lock_mode == SpeedLockMode::RegularSpeed {
            let dist = (150.0 * h * (target_time_ms - r - n) / 1000.0).ceil();
            return dist as i32;
        }

        let f = self.lock_mode.factor(stats);

        // Calculate integral of BPM from R to T, taking into account BPM changes and STOPs
        // When T >= R:
        // Find current BPM at R
        let mut curr_bpm = base_bpm.abs();
        for row in rows {
            if row.time_ms <= r {
                if let Some(b) = row.bpm_change {
                    curr_bpm = b.abs();
                }
            } else {
                break;
            }
        }

        // Integrate between r and target_time_ms
        if target_time_ms >= r {
            let mut total_distance = 0.0;
            let mut last_t = r;
            let mut bpm_during = curr_bpm;

            for row in rows {
                if row.time_ms <= r {
                    continue;
                }
                if row.time_ms > target_time_ms {
                    break;
                }

                // Distance up to this row
                let dt = row.time_ms - last_t;
                total_distance += bpm_during * h * f * dt / 1000.0;

                // Subtract STOP offset if this row had a STOP (so notes stop scrolling during STOP)
                if row.stop_ms > 0.0 {
                    total_distance -= bpm_during * h * f * row.stop_ms / 1000.0;
                }

                if let Some(b) = row.bpm_change {
                    bpm_during = b.abs();
                }
                last_t = row.time_ms;
            }

            let dt_remain = target_time_ms - last_t;
            total_distance += bpm_during * h * f * dt_remain / 1000.0;

            total_distance.ceil() as i32
        } else {
            // target_time_ms < r: note has already passed the judgement line
            let dt = target_time_ms - r - n;
            (curr_bpm * h * f * dt / 1000.0).ceil() as i32
        }
    }
}
