// BMS chart timing and timeline generator

use crate::bms::parser::{NoteKind, ParsedBms};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone)]
pub struct TimedLaneObject {
    pub lane: usize,
    pub kind: NoteKind,
    pub wav_id: String,
    pub time_ms: f64,
}

#[derive(Debug, Clone)]
pub struct TimelineRow {
    pub time_ms: f64,
    pub measure: usize,
    pub is_measure_line: bool,
    pub lane_objects: Vec<TimedLaneObject>,
    pub bgm_wavs: Vec<String>,
    pub bga_base: Option<String>,
    pub bga_miss: Option<String>,
    pub bga_layer: Option<String>,
    pub bpm_change: Option<f64>, // Original signed value
    pub stop_ms: f64,
}

#[derive(Debug, Clone, Default)]
pub struct BpmStats {
    pub min_bpm: f64,
    pub max_bpm: f64,
    pub note_min_bpm: f64,
    pub note_max_bpm: f64,
    pub main_bpm_time: f64,
    pub main_bpm_notes: f64,
}

#[derive(Debug, Clone)]
pub struct MeasureStartInfo {
    pub measure: usize,
    pub time_ms: f64,
    pub bpm: f64,
    pub holding_lanes: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct Timeline {
    pub rows: Vec<TimelineRow>,
    pub stats: BpmStats,
    pub measure_starts: Vec<MeasureStartInfo>,
    pub first_negative_bpm_time: Option<f64>,
    pub total_length_ms: f64,
}

pub fn create_timeline(bms: &ParsedBms) -> Timeline {
    let mut rows: Vec<TimelineRow> = Vec::new();
    let base_bpm = if bms.header.base_bpm.is_finite() && bms.header.base_bpm != 0.0 {
        bms.header.base_bpm
    } else {
        130.0
    };
    let mut current_bpm = base_bpm.abs();
    let mut t = 0.0;
    let mut p = 0.0; // Current tick position in measure

    let mut first_negative_bpm_time: Option<f64> = None;

    // Pre-organize events by measure
    let mut events_by_measure: BTreeMap<usize, Vec<&crate::bms::parser::MeasureEvent>> =
        BTreeMap::new();
    for ev in &bms.events {
        events_by_measure.entry(ev.measure).or_default().push(ev);
    }

    let max_measure = bms.max_measure;

    for m in 0..=max_measure {
        let raw_mult = bms.measure_lengths.get(&m).copied().unwrap_or(1.0);
        let length_mult = if raw_mult.is_finite() && raw_mult > 0.0 { raw_mult } else { 1.0 };
        let measure_total_ticks = 192.0 * length_mult;

        // 1. If m > 0, advance remaining ticks from previous measure
        if m > 0 {
            let raw_prev_mult = bms.measure_lengths.get(&(m - 1)).copied().unwrap_or(1.0);
            let prev_mult = if raw_prev_mult.is_finite() && raw_prev_mult > 0.0 { raw_prev_mult } else { 1.0 };
            let prev_total_ticks = 192.0 * prev_mult;
            let remaining_ticks = prev_total_ticks - p;
            if remaining_ticks > 0.0 {
                let delta_ms = remaining_ticks * 60000.0 / (current_bpm * 48.0);
                if delta_ms.is_finite() && (t + delta_ms).is_finite() {
                    t += delta_ms;
                }
            }

            // Create measure line row
            rows.push(TimelineRow {
                time_ms: t,
                measure: m,
                is_measure_line: true,
                lane_objects: Vec::new(),
                bgm_wavs: Vec::new(),
                bga_base: None,
                bga_miss: None,
                bga_layer: None,
                bpm_change: None,
                stop_ms: 0.0,
            });
            p = 0.0;
        }

        // 2. Process events in this measure
        if let Some(ev_list) = events_by_measure.get(&m) {
            for ev in ev_list {
                let frac = ev.fraction;
                let tick_pos = if frac.1 > 0 {
                    measure_total_ticks * (frac.0 as f64) / (frac.1 as f64)
                } else {
                    0.0
                };

                let delta_ticks = tick_pos - p;
                if delta_ticks > 0.0 {
                    let delta_ms = delta_ticks * 60000.0 / (current_bpm * 48.0);
                    if delta_ms.is_finite() && (t + delta_ms).is_finite() {
                        t += delta_ms;
                    }
                }

                // Check if row already exists at this exact time (e.g. from measure line)
                let row_idx = if let Some(last) = rows.last_mut() {
                    if (last.time_ms - t).abs() < 1e-6 {
                        rows.len() - 1
                    } else {
                        rows.push(TimelineRow {
                            time_ms: t,
                            measure: m,
                            is_measure_line: false,
                            lane_objects: Vec::new(),
                            bgm_wavs: Vec::new(),
                            bga_base: None,
                            bga_miss: None,
                            bga_layer: None,
                            bpm_change: None,
                            stop_ms: 0.0,
                        });
                        rows.len() - 1
                    }
                } else {
                    rows.push(TimelineRow {
                        time_ms: t,
                        measure: m,
                        is_measure_line: false,
                        lane_objects: Vec::new(),
                        bgm_wavs: Vec::new(),
                        bga_base: None,
                        bga_miss: None,
                        bga_layer: None,
                        bpm_change: None,
                        stop_ms: 0.0,
                    });
                    rows.len() - 1
                };

                // Apply BPM change if present
                let mut new_bpm = None;
                if let Some(val) = ev.bpm_change_hex {
                    if val.is_finite() && val != 0.0 {
                        new_bpm = Some(val);
                    }
                }
                if let Some(ref bpm_id) = ev.bpm_change_table {
                    if let Some(&val) = bms.header.bpm_table.get(bpm_id) {
                        if val.is_finite() && val != 0.0 {
                            new_bpm = Some(val);
                        }
                    }
                }

                if let Some(val) = new_bpm {
                    rows[row_idx].bpm_change = Some(val);
                    if val < 0.0 && first_negative_bpm_time.is_none() {
                        first_negative_bpm_time = Some(t);
                    }
                    current_bpm = val.abs();
                }

                // Append lane objects
                for lane_obj in &ev.lane_objects {
                    rows[row_idx].lane_objects.push(TimedLaneObject {
                        lane: lane_obj.lane,
                        kind: lane_obj.kind,
                        wav_id: lane_obj.wav_id.clone(),
                        time_ms: t,
                    });
                }

                // Append BGMs
                for bgm in &ev.bgm_wavs {
                    rows[row_idx].bgm_wavs.push(bgm.clone());
                }

                if let Some(ref bga) = ev.bga_base {
                    rows[row_idx].bga_base = Some(bga.clone());
                }
                if let Some(ref miss) = ev.bga_miss {
                    rows[row_idx].bga_miss = Some(miss.clone());
                }
                if let Some(ref layer) = ev.bga_layer {
                    rows[row_idx].bga_layer = Some(layer.clone());
                }

                // Handle STOPs
                if let Some(ref stop_id) = ev.stop_table {
                    if let Some(&stop_ticks) = bms.header.stop_table.get(stop_id) {
                        if stop_ticks.is_finite() && stop_ticks > 0.0 {
                            // S = stop_ticks * 60000 / (current_bpm * 48)
                            let stop_duration = stop_ticks * 60000.0 / (current_bpm * 48.0);
                            if stop_duration.is_finite() && (t + stop_duration).is_finite() {
                                rows[row_idx].stop_ms += stop_duration;
                                t += stop_duration;
                            }
                        }
                    }
                }

                p = tick_pos;
            }
        }
    }

    // Calculate BPM statistics
    let stats = calculate_bpm_stats(base_bpm, &rows);

    // Calculate measure start info
    let measure_starts = calculate_measure_starts(&rows, base_bpm);

    let total_length_ms = rows
        .iter()
        .filter_map(|r| {
            if first_negative_bpm_time.map_or(false, |neg| r.time_ms >= neg) {
                None
            } else {
                Some(r.time_ms)
            }
        })
        .fold(0.0f64, |acc, val| acc.max(val));

    Timeline {
        rows,
        stats,
        measure_starts,
        first_negative_bpm_time,
        total_length_ms,
    }
}

fn calculate_bpm_stats(base_bpm: f64, rows: &[TimelineRow]) -> BpmStats {
    let mut bpm_duration: HashMap<i64, f64> = HashMap::new(); // bpm * 1000 -> duration_ms
    let mut bpm_notes: HashMap<i64, usize> = HashMap::new();

    let mut curr_bpm = base_bpm;
    let mut last_time = 0.0;

    for row in rows {
        let dt = (row.time_ms - last_time).max(0.0);
        if dt.is_finite() {
            let key = (curr_bpm * 1000.0).round() as i64;
            *bpm_duration.entry(key).or_default() += dt;
        }

        if let Some(new_b) = row.bpm_change {
            curr_bpm = new_b;
            if new_b < 0.0 {
                let neg_key = (new_b * 1000.0).round() as i64;
                bpm_duration.entry(neg_key).or_default(); // 0 duration
            }
        }

        // Count notes at post-change BPM
        let note_bpm_key = (curr_bpm.abs() * 1000.0).round() as i64;
        for _ in &row.lane_objects {
            *bpm_notes.entry(note_bpm_key).or_default() += 1;
        }

        last_time = row.time_ms;
    }

    // Min / max BPM
    let mut min_bpm = base_bpm;
    let mut max_bpm = base_bpm;
    for &k in bpm_duration.keys() {
        let b = (k as f64) / 1000.0;
        min_bpm = min_bpm.min(b);
        max_bpm = max_bpm.max(b);
    }

    // Note min / max BPM
    let (note_min_bpm, note_max_bpm) = if bpm_notes.is_empty() {
        (min_bpm, max_bpm)
    } else {
        let mut n_min = f64::INFINITY;
        let mut n_max = f64::NEG_INFINITY;
        for &k in bpm_notes.keys() {
            let b = (k as f64) / 1000.0;
            n_min = n_min.min(b);
            n_max = n_max.max(b);
        }
        (n_min, n_max)
    };

    // Main BPM (time): longest duration, tie-breaker larger BPM
    let mut main_bpm_time = base_bpm;
    let mut max_dur = -1.0;
    for (&k, &dur) in &bpm_duration {
        let b = (k as f64) / 1000.0;
        if dur > max_dur || ((dur - max_dur).abs() < 1e-4 && b > main_bpm_time) {
            max_dur = dur;
            main_bpm_time = b;
        }
    }

    // Main BPM (notes): most notes, tie-breaker larger BPM
    let mut main_bpm_notes = main_bpm_time;
    let mut max_notes = 0;
    for (&k, &cnt) in &bpm_notes {
        let b = (k as f64) / 1000.0;
        if cnt > max_notes || (cnt == max_notes && b > main_bpm_notes) {
            max_notes = cnt;
            main_bpm_notes = b;
        }
    }

    BpmStats {
        min_bpm,
        max_bpm,
        note_min_bpm,
        note_max_bpm,
        main_bpm_time,
        main_bpm_notes,
    }
}

fn calculate_measure_starts(rows: &[TimelineRow], base_bpm: f64) -> Vec<MeasureStartInfo> {
    // Collect LN end timestamps per lane (already sorted because rows are ordered by time_ms).
    let mut ends_by_lane: HashMap<usize, Vec<f64>> = HashMap::new();
    for row in rows {
        for obj in &row.lane_objects {
            if obj.kind == NoteKind::LongNoteEnd {
                ends_by_lane.entry(obj.lane).or_default().push(obj.time_ms);
            }
        }
    }

    // Build (lane, start_time_ms, end_time_ms) intervals in encounter order.
    let mut intervals: Vec<(usize, f64, f64)> = Vec::new();
    for row in rows {
        for obj in &row.lane_objects {
            if obj.kind == NoteKind::LongNoteStart {
                if let Some(ends) = ends_by_lane.get(&obj.lane) {
                    let pos = ends.partition_point(|&et| et <= obj.time_ms);
                    if let Some(&end_t) = ends.get(pos) {
                        intervals.push((obj.lane, obj.time_ms, end_t));
                    }
                }
            }
        }
    }

    let mut result = Vec::new();
    let mut curr_bpm = base_bpm;
    let mut current_measure = None;
    let mut next_interval = 0;
    let mut active: Vec<(usize, f64)> = Vec::new(); // (lane, end_time_ms)

    for row in rows {
        if let Some(b) = row.bpm_change {
            curr_bpm = b.abs();
        }

        if current_measure != Some(row.measure) {
            current_measure = Some(row.measure);
            let t = row.time_ms;

            while next_interval < intervals.len() && intervals[next_interval].1 < t {
                let (lane, _start_t, end_t) = intervals[next_interval];
                if end_t > t {
                    active.push((lane, end_t));
                }
                next_interval += 1;
            }
            active.retain(|&(_, end_t)| end_t > t);

            let holding = active.iter().map(|&(lane, _)| lane).collect();

            result.push(MeasureStartInfo {
                measure: row.measure,
                time_ms: row.time_ms,
                bpm: curr_bpm,
                holding_lanes: holding,
            });
        }
    }

    result
}

/// Creates a speed-scaled timeline where time is divided by s = 2^(k/12) and BPM multiplied by s
pub fn scale_timeline_speed(timeline: &Timeline, speed_step: i32) -> Timeline {
    if speed_step == 0 {
        return timeline.clone();
    }

    let s = 2.0f64.powf(speed_step as f64 / 12.0);
    if !s.is_finite() || s <= 0.0 {
        return timeline.clone();
    }

    let mut scaled = timeline.clone();
    for row in &mut scaled.rows {
        row.time_ms /= s;
        row.stop_ms /= s;
        if let Some(b) = row.bpm_change {
            row.bpm_change = Some(b * s);
        }
        for obj in &mut row.lane_objects {
            obj.time_ms /= s;
        }
    }

    if let Some(neg) = scaled.first_negative_bpm_time {
        scaled.first_negative_bpm_time = Some(neg / s);
    }
    scaled.total_length_ms /= s;

    for m in &mut scaled.measure_starts {
        m.time_ms /= s;
        m.bpm *= s;
    }

    scaled
}
