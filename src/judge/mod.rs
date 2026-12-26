// Judgement, combo, gauge, and score engine

use crate::bms::parser::NoteKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum JudgeGrade {
    EmptyPoor,
    Poor,
    Bad,
    Good,
    Great,
    PGreat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimingIndicator {
    Fast,
    Slow,
}

#[derive(Debug, Clone, Copy)]
pub struct JudgeWindows {
    pub pgreat: f64,
    pub great: f64,
    pub good: f64,
    pub bad: f64,
    pub scratch_mult: f64,
    pub ln_end_mult: f64,
}

impl JudgeWindows {
    pub fn from_rank(rank: i32) -> Self {
        let (pgreat, great, good, scratch_mult, ln_end_mult) = match rank {
            0 => (8.0, 24.0, 40.0, 1.1, 1.2),
            1 => (15.0, 30.0, 60.0, 1.1, 1.3),
            2 => (18.0, 40.0, 100.0, 1.2, 1.5),
            _ => (21.0, 60.0, 120.0, 1.2, 1.5),
        };
        Self {
            pgreat,
            great,
            good,
            bad: 200.0,
            scratch_mult,
            ln_end_mult,
        }
    }

    pub fn get_mult(&self, is_scratch: bool, is_ln_end: bool) -> f64 {
        if is_scratch && is_ln_end {
            self.scratch_mult.max(self.ln_end_mult)
        } else if is_scratch {
            self.scratch_mult
        } else if is_ln_end {
            self.ln_end_mult
        } else {
            1.0
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct JudgeCounts {
    pub pgreat: usize,
    pub great: usize,
    pub good: usize,
    pub bad: usize,
    pub poor: usize,
    pub empty_poor: usize,
    pub fast_count: usize,
    pub slow_count: usize,
}

#[derive(Debug, Clone)]
pub struct JudgeState {
    pub legacy_ln_mode: bool,
    pub windows: JudgeWindows,
    pub total: f64,
    pub n: usize,
    pub gauge: f64,
    pub combo: usize,
    pub max_combo: usize,
    pub combo_breaks: usize,
    pub ex_score: usize,
    pub counts: JudgeCounts,
    pub last_judge: Option<(JudgeGrade, TimingIndicator, f64)>, // (grade, timing, delta_ms)
    pub miss_bga_timer_ms: f64,
    pub total_good_delta_sum: f64,
    pub total_good_count: usize,
}

impl JudgeState {
    pub fn new(windows: JudgeWindows, total: f64, n: usize, start_measure: usize, legacy_ln: bool) -> Self {
        let initial_gauge = if start_measure == 0 { 20.0 } else { 2.0 };
        let safe_total = if total.is_finite() && total >= 0.0 { total } else { 300.0 };
        Self {
            legacy_ln_mode: legacy_ln,
            windows,
            total: safe_total,
            n: n.max(1),
            gauge: initial_gauge,
            combo: 0,
            max_combo: 0,
            combo_breaks: 0,
            ex_score: 0,
            counts: JudgeCounts::default(),
            last_judge: None,
            miss_bga_timer_ms: 0.0,
            total_good_delta_sum: 0.0,
            total_good_count: 0,
        }
    }

    pub fn average_error_ms(&self) -> f64 {
        if self.total_good_count > 0 {
            self.total_good_delta_sum / (self.total_good_count as f64)
        } else {
            0.0
        }
    }

    pub fn apply_judge(&mut self, grade: JudgeGrade, delta_ms: f64, is_autoplay: bool) {
        let b = self.total / (self.n as f64);

        let timing = if is_autoplay {
            TimingIndicator::Slow
        } else if grade == JudgeGrade::Poor {
            TimingIndicator::Slow
        } else if delta_ms > 0.0 {
            TimingIndicator::Fast
        } else {
            TimingIndicator::Slow
        };

        if grade >= JudgeGrade::Good {
            self.total_good_delta_sum += delta_ms;
            self.total_good_count += 1;
        }

        match grade {
            JudgeGrade::PGreat => {
                self.counts.pgreat += 1;
                self.combo += 1;
                self.gauge = (self.gauge + b).min(100.0);
                self.ex_score += 2;
                if timing == TimingIndicator::Fast {
                    self.counts.fast_count += 1;
                } else {
                    self.counts.slow_count += 1;
                }
            }
            JudgeGrade::Great => {
                self.counts.great += 1;
                self.combo += 1;
                self.gauge = (self.gauge + b).min(100.0);
                self.ex_score += 1;
                if timing == TimingIndicator::Fast {
                    self.counts.fast_count += 1;
                } else {
                    self.counts.slow_count += 1;
                }
            }
            JudgeGrade::Good => {
                self.counts.good += 1;
                self.combo += 1;
                self.gauge = (self.gauge + b / 2.0).min(100.0);
                if timing == TimingIndicator::Fast {
                    self.counts.fast_count += 1;
                } else {
                    self.counts.slow_count += 1;
                }
            }
            JudgeGrade::Bad => {
                self.counts.bad += 1;
                self.combo = 0;
                self.combo_breaks += 1;
                self.gauge = (self.gauge - 4.0).max(2.0); // Floor rule: never below 2.0
                self.miss_bga_timer_ms = 500.0;
                if timing == TimingIndicator::Fast {
                    self.counts.fast_count += 1;
                } else {
                    self.counts.slow_count += 1;
                }
            }
            JudgeGrade::Poor => {
                self.counts.poor += 1;
                self.combo = 0;
                self.combo_breaks += 1;
                self.gauge = (self.gauge - 6.0).max(2.0); // Floor rule
                self.miss_bga_timer_ms = 500.0;
                self.counts.slow_count += 1;
            }
            JudgeGrade::EmptyPoor => {
                self.counts.empty_poor += 1;
                // Combo unchanged
                self.gauge = (self.gauge - 2.0).max(2.0); // Floor rule
                self.miss_bga_timer_ms = 500.0;
                if timing == TimingIndicator::Fast {
                    self.counts.fast_count += 1;
                } else {
                    self.counts.slow_count += 1;
                }
            }
        }

        self.max_combo = self.max_combo.max(self.combo);
        if grade != JudgeGrade::EmptyPoor {
            self.last_judge = Some((grade, timing, delta_ms));
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlayNote {
    pub id: usize,
    pub lane: usize,
    pub kind: NoteKind,
    pub time_ms: f64,
    pub wav_id: String,
    pub judged: bool,
    pub paired_end_id: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct LanePlayState {
    pub holding_ln: Option<(usize, JudgeGrade)>, // (ln_start_id, deferred_start_grade)
    pub last_keysound: Option<String>,
}

pub struct PlayEngine {
    pub notes: Vec<PlayNote>,
    pub lane_states: [LanePlayState; 20],
    pub judge: JudgeState,
    pub autoplay: bool,
    pub judge_offset_ms: f64,
    pub hit_events: Vec<(usize, JudgeGrade)>,
}

impl PlayEngine {
    pub fn new(
        notes: Vec<PlayNote>,
        windows: JudgeWindows,
        total: f64,
        start_measure: usize,
        legacy_ln: bool,
        autoplay: bool,
    ) -> Self {
        let n = if legacy_ln {
            notes.iter().filter(|n| n.kind != NoteKind::LongNoteEnd && n.kind != NoteKind::Invisible).count()
        } else {
            notes.iter().filter(|n| n.kind != NoteKind::Invisible).count()
        };

        const INIT_STATE: LanePlayState = LanePlayState {
            holding_ln: None,
            last_keysound: None,
        };

        Self {
            notes,
            lane_states: [INIT_STATE; 20],
            judge: JudgeState::new(windows, total, n, start_measure, legacy_ln),
            autoplay,
            judge_offset_ms: 0.0,
            hit_events: Vec::new(),
        }
    }

    pub fn drain_hit_events(&mut self) -> Vec<(usize, JudgeGrade)> {
        std::mem::take(&mut self.hit_events)
    }

    /// Finds target note for key press in a lane
    fn find_target_note(&self, lane: usize, now_ms: f64) -> Option<usize> {
        let is_scratch = lane == 0 || lane == 10;
        let good_window = self.judge.windows.good * self.judge.windows.get_mult(is_scratch, false);

        // Find earliest unjudged note in this lane
        let mut first_unjudged = None;
        let mut second_unjudged = None;

        for (idx, note) in self.notes.iter().enumerate() {
            if note.lane == lane && !note.judged && note.kind != NoteKind::Invisible {
                if first_unjudged.is_none() {
                    first_unjudged = Some(idx);
                } else if second_unjudged.is_none() {
                    second_unjudged = Some(idx);
                    break;
                }
            }
        }

        let first_idx = match first_unjudged {
            Some(i) => i,
            None => return None,
        };

        let d1 = self.notes[first_idx].time_ms - now_ms - self.judge_offset_ms;

        // Late note concession:
        // If first note is already later than -GOOD*s, and second note is within |d| <= GOOD*s:
        if d1 < -good_window {
            if let Some(second_idx) = second_unjudged {
                let d2 = self.notes[second_idx].time_ms - now_ms - self.judge_offset_ms;
                if d2.abs() <= good_window || d2 < -good_window {
                    return Some(second_idx);
                }
            }
        }

        Some(first_idx)
    }

    /// Handles key down event
    pub fn on_key_down(&mut self, lane: usize, now_ms: f64) -> Option<String> {
        if self.autoplay || lane >= 20 || !now_ms.is_finite() {
            return None;
        }

        // Update keysound
        let target_idx_opt = self.find_target_note(lane, now_ms);
        let mut sound_to_play = None;
        if let Some(target_idx) = target_idx_opt {
            let wav = self.notes[target_idx].wav_id.clone();
            if !wav.is_empty() {
                self.lane_states[lane].last_keysound = Some(wav.clone());
                sound_to_play = Some(wav);
            }
        } else if let Some(ref last) = self.lane_states[lane].last_keysound {
            sound_to_play = Some(last.clone());
        }

        let is_scratch = lane == 0 || lane == 10;
        let mult = self.judge.windows.get_mult(is_scratch, false);

        if let Some(target_idx) = target_idx_opt {
            let note_time = self.notes[target_idx].time_ms;
            let d = note_time - now_ms - self.judge_offset_ms;
            let note_kind = self.notes[target_idx].kind;

            if d <= 500.0 && d >= -200.0 {
                let abs_d = d.abs();
                let grade = if abs_d <= self.judge.windows.pgreat * mult {
                    JudgeGrade::PGreat
                } else if abs_d <= self.judge.windows.great * mult {
                    JudgeGrade::Great
                } else if abs_d <= self.judge.windows.good * mult {
                    JudgeGrade::Good
                } else if abs_d <= 200.0 {
                    JudgeGrade::Bad
                } else {
                    JudgeGrade::EmptyPoor
                };

                if grade != JudgeGrade::EmptyPoor {
                    self.notes[target_idx].judged = true;
                    self.hit_events.push((lane, grade));

                    if note_kind == NoteKind::LongNoteStart {
                        if grade >= JudgeGrade::Good {
                            // Hold start
                            self.lane_states[lane].holding_ln = Some((target_idx, grade));
                            if !self.judge.legacy_ln_mode {
                                // New mode: judge immediately
                                self.judge.apply_judge(grade, d, false);
                            }
                        } else {
                            // Start is BAD: LN failed
                            if self.judge.legacy_ln_mode {
                                self.judge.apply_judge(JudgeGrade::Bad, d, false);
                            } else {
                                // New mode: BAD + POOR (-10 gauge)
                                self.judge.apply_judge(JudgeGrade::Bad, d, false);
                                self.judge.apply_judge(JudgeGrade::Poor, -201.0, false);
                            }
                            if let Some(end_id) = self.notes[target_idx].paired_end_id {
                                if end_id < self.notes.len() {
                                    self.notes[end_id].judged = true;
                                }
                            }
                        }
                    } else {
                        // Regular note
                        self.judge.apply_judge(grade, d, false);
                    }
                } else {
                    // Early press between 200 and 500 ms -> Empty Poor
                    self.judge.apply_judge(JudgeGrade::EmptyPoor, d, false);
                }
            }
        } else {
            // No note in range
            self.judge.apply_judge(JudgeGrade::EmptyPoor, 0.0, false);
        }

        sound_to_play
    }

    /// Handles key up event
    pub fn on_key_up(&mut self, lane: usize, now_ms: f64) {
        if self.autoplay || lane >= 20 || !now_ms.is_finite() {
            return;
        }

        let is_scratch = lane == 0 || lane == 10;
        let s_end = self.judge.windows.get_mult(is_scratch, true);

        if let Some((start_idx, deferred_start)) = self.lane_states[lane].holding_ln.take() {
            let end_idx = self.notes.get(start_idx).and_then(|n| n.paired_end_id);
            if let Some(ei) = end_idx {
                if ei < self.notes.len() && !self.notes[ei].judged {
                    let d_end = self.notes[ei].time_ms - now_ms - self.judge_offset_ms;
                    self.notes[ei].judged = true;

                    let abs_d = d_end.abs();
                    let release_grade = if abs_d <= self.judge.windows.pgreat * s_end {
                        JudgeGrade::PGreat
                    } else if abs_d <= self.judge.windows.great * s_end {
                        JudgeGrade::Great
                    } else if abs_d <= self.judge.windows.good * s_end {
                        JudgeGrade::Good
                    } else {
                        JudgeGrade::Bad
                    };

                    if self.judge.legacy_ln_mode {
                        // Resolved grade is min(release_grade, deferred_start)
                        let final_grade = release_grade.min(deferred_start);
                        self.judge.apply_judge(final_grade, d_end, false);
                        self.hit_events.push((lane, final_grade));
                    } else {
                        // New mode: release grade applied separately
                        self.judge.apply_judge(release_grade, d_end, false);
                        self.hit_events.push((lane, release_grade));
                    }
                }
            }
        }
    }

    /// Updates autoplay and checks for misses (POOR) on notes where d < -200
    pub fn update(&mut self, now_ms: f64, delta_frame_ms: f64) -> Vec<String> {
        let mut keysounds = Vec::new();
        if !now_ms.is_finite() {
            return keysounds;
        }
        let delta_frame_ms = if delta_frame_ms.is_finite() && delta_frame_ms >= 0.0 {
            delta_frame_ms
        } else {
            0.0
        };

        if self.judge.miss_bga_timer_ms > 0.0 {
            self.judge.miss_bga_timer_ms = (self.judge.miss_bga_timer_ms - delta_frame_ms).max(0.0);
        }

        if self.autoplay {
            // Autoplay judges everything exactly at note_time
            for idx in 0..self.notes.len() {
                if !self.notes[idx].judged && self.notes[idx].time_ms <= now_ms {
                    self.notes[idx].judged = true;
                    let kind = self.notes[idx].kind;
                    let wav = self.notes[idx].wav_id.clone();
                    if !wav.is_empty() {
                        keysounds.push(wav);
                    }

                    if kind == NoteKind::Invisible {
                        continue;
                    }

                    self.hit_events.push((self.notes[idx].lane, JudgeGrade::PGreat));

                    if self.judge.legacy_ln_mode {
                        if kind != NoteKind::LongNoteEnd {
                            self.judge.apply_judge(JudgeGrade::PGreat, 0.0, true);
                        }
                    } else {
                        self.judge.apply_judge(JudgeGrade::PGreat, 0.0, true);
                    }
                }
            }
            return keysounds;
        }

        // Check misses (d < -200) for regular notes and LN starts
        for idx in 0..self.notes.len() {
            if !self.notes[idx].judged && self.notes[idx].kind != NoteKind::Invisible {
                let d = self.notes[idx].time_ms - now_ms - self.judge_offset_ms;
                if d < -200.0 {
                    self.notes[idx].judged = true;
                    let kind = self.notes[idx].kind;
                    let lane = self.notes[idx].lane;

                    if kind == NoteKind::LongNoteStart {
                        // LN start missed
                        if lane < 20 {
                            self.lane_states[lane].holding_ln = None;
                        }
                        if let Some(end_id) = self.notes[idx].paired_end_id {
                            if end_id < self.notes.len() {
                                self.notes[end_id].judged = true;
                            }
                        }

                        if self.judge.legacy_ln_mode {
                            self.judge.apply_judge(JudgeGrade::Poor, d, false);
                        } else {
                            // New mode: 2x POOR
                            self.judge.apply_judge(JudgeGrade::Poor, d, false);
                            self.judge.apply_judge(JudgeGrade::Poor, d, false);
                        }
                    } else if kind == NoteKind::Regular {
                        self.judge.apply_judge(JudgeGrade::Poor, d, false);
                    }
                }
            }
        }

        // Check holding LNs in Legacy mode that passed end time while held:
        // "끝 시각을 지나가는 순간 (d_end <= 0) 아직 누르고 있으면 -> 보류한 시작 판정 확정되고 홀드 해제"
        for lane in 0..20 {
            if let Some((start_idx, deferred_start)) = self.lane_states[lane].holding_ln {
                if let Some(end_idx) = self.notes.get(start_idx).and_then(|n| n.paired_end_id) {
                    if end_idx < self.notes.len() && !self.notes[end_idx].judged {
                        let d_end = self.notes[end_idx].time_ms - now_ms - self.judge_offset_ms;
                        if self.judge.legacy_ln_mode {
                            if d_end <= 0.0 {
                                self.notes[end_idx].judged = true;
                                self.lane_states[lane].holding_ln = None;
                                self.judge.apply_judge(deferred_start, d_end, false);
                            }
                        } else {
                            // New mode: if holding past d_end < -GOOD*s_end without releasing -> BAD
                            let is_scratch = lane == 0 || lane == 10;
                            let s_end = self.judge.windows.get_mult(is_scratch, true);
                            if d_end < -self.judge.windows.good * s_end {
                                self.notes[end_idx].judged = true;
                                self.lane_states[lane].holding_ln = None;
                                self.judge.apply_judge(JudgeGrade::Bad, d_end, false);
                            }
                        }
                    }
                }
            }
        }

        keysounds
    }
}
