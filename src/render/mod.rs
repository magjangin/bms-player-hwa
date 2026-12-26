pub mod bga;
pub mod canvas;
pub mod font;
mod hud;
pub mod procedural;
mod standby;

use crate::bms::parser::NoteKind;
use crate::bms::style::PlayStyle;
use crate::judge::{JudgeGrade, TimingIndicator};
use crate::render::bga::BgaPlayer;
use crate::render::canvas::{Canvas, Color, CANVAS_HEIGHT, CANVAS_WIDTH};
use crate::render::font::FontRenderer;
use crate::render::procedural::ProceduralTextures;
use crate::scroll::{ScrollCalculator, SpeedLockMode};
use crate::timing::{Timeline, TimelineRow};

/// Per-frame cumulative scroll lookup matching `ScrollCalculator::compute_distance`
/// in O(rows + queries * log(rows)) instead of O(queries * rows).
struct ScrollFrameCache {
    is_regular_speed: bool,
    r: f64,
    n: f64,
    h: f64,
    hf: f64,
    curr_bpm: f64,
    prefix: Vec<(f64, f64, f64)>, // (row_time_ms, dist_after_row, bpm_after)
}

impl ScrollFrameCache {
    fn new(
        scroll: &ScrollCalculator,
        now_ms: f64,
        rows: &[TimelineRow],
        base_bpm: f64,
        stats: &crate::timing::BpmStats,
        first_neg_time: Option<f64>,
    ) -> Self {
        let h = if scroll.high_speed.is_finite() {
            scroll.high_speed.max(0.25)
        } else {
            1.0
        };
        let n = if scroll.note_timing_offset_ms.is_finite() {
            scroll.note_timing_offset_ms
        } else {
            0.0
        };
        let now_ms = if now_ms.is_finite() { now_ms } else { 0.0 };
        let base_bpm = if base_bpm.is_finite() { base_bpm.abs() } else { 130.0 };
        let r = match first_neg_time {
            Some(neg_t) if neg_t.is_finite() && now_ms >= neg_t => neg_t - (now_ms - neg_t),
            _ => now_ms,
        };

        if scroll.lock_mode == SpeedLockMode::RegularSpeed {
            return Self {
                is_regular_speed: true,
                r,
                n,
                h,
                hf: 150.0 * h / 1000.0,
                curr_bpm: 150.0,
                prefix: Vec::new(),
            };
        }

        let raw_f = scroll.lock_mode.factor(stats);
        let f = if raw_f.is_finite() && raw_f > 0.0 { raw_f } else { 1.0 };
        let hf = h * f / 1000.0;
        let start_idx = rows.partition_point(|row| row.time_ms <= r);
        let mut curr_bpm = base_bpm;
        for row in rows[..start_idx].iter().rev() {
            if let Some(b) = row.bpm_change {
                curr_bpm = b.abs();
                break;
            }
        }

        let tail = &rows[start_idx..];
        let mut prefix = Vec::with_capacity(tail.len());
        let mut total_distance = 0.0;
        let mut last_t = r;
        let mut bpm_during = curr_bpm;

        for row in tail {
            let dt = row.time_ms - last_t;
            total_distance += bpm_during * hf * dt;
            if row.stop_ms > 0.0 {
                total_distance -= bpm_during * hf * row.stop_ms;
            }
            if let Some(b) = row.bpm_change {
                bpm_during = b.abs();
            }
            last_t = row.time_ms;
            prefix.push((row.time_ms, total_distance, bpm_during));
        }

        Self {
            is_regular_speed: false,
            r,
            n,
            h,
            hf,
            curr_bpm,
            prefix,
        }
    }

    fn distance(&self, target_time_ms: f64) -> i32 {
        if !target_time_ms.is_finite() {
            return 0;
        }
        if self.is_regular_speed {
            return (150.0 * self.h * (target_time_ms - self.r - self.n) / 1000.0).ceil() as i32;
        }
        if target_time_ms >= self.r {
            let k = self.prefix.partition_point(|p| p.0 <= target_time_ms);
            let total_distance = if k == 0 {
                self.curr_bpm * self.hf * (target_time_ms - self.r)
            } else {
                let (row_t, row_dist, bpm_after) = self.prefix[k - 1];
                row_dist + bpm_after * self.hf * (target_time_ms - row_t)
            };
            total_distance.ceil() as i32
        } else {
            (self.curr_bpm * self.hf * (target_time_ms - self.r - self.n)).ceil() as i32
        }
    }
}

pub struct VisualRenderer {
    pub canvas: Canvas,
    pub font: FontRenderer,
    pub bga: BgaPlayer,
    // Keybeam animation progress per lane: 1.0 down, decays to 0.0
    keybeam_timers: [f32; 20],
    // Hit explosions: Vec<(cx, cy, JudgeGrade, Color, age_ms)>
    explosions: Vec<(i32, i32, JudgeGrade, Color, f32)>,
    // Judgement popup animation
    judge_popup: Option<(JudgeGrade, TimingIndicator, f32)>, // (grade, timing, age_ms)
    combo_anim_ms: f32,
    turntable_angle: f32,
}

impl VisualRenderer {
    pub fn new() -> Self {
        Self {
            canvas: Canvas::new(CANVAS_WIDTH, CANVAS_HEIGHT),
            font: FontRenderer::new(),
            bga: BgaPlayer::new(),
            keybeam_timers: [0.0; 20],
            explosions: Vec::new(),
            judge_popup: None,
            combo_anim_ms: 0.0,
            turntable_angle: 0.0,
        }
    }

    pub fn trigger_key_down(&mut self, lane: usize) {
        if lane < 20 {
            self.keybeam_timers[lane] = 1.0;
        }
    }

    pub fn trigger_hit_explosion(&mut self, cx: i32, cy: i32, grade: JudgeGrade, color: Color) {
        const MAX_EXPLOSIONS: usize = 256;
        if self.explosions.len() >= MAX_EXPLOSIONS {
            self.explosions.remove(0);
        }
        self.explosions.push((cx, cy, grade, color, 0.0));
    }

    pub fn trigger_judge_popup(&mut self, grade: JudgeGrade, timing: TimingIndicator) {
        self.judge_popup = Some((grade, timing, 0.0));
        self.combo_anim_ms = 0.0;
    }

    pub fn update_animations(&mut self, delta_ms: f32, is_scratch_held: bool, held_lanes: &[bool; 20]) {
        let delta_ms = if delta_ms.is_finite() && delta_ms >= 0.0 {
            delta_ms
        } else {
            0.0
        };
        // Keybeam update: lanes held down stay at 1.0 full brightness; released lanes decay smoothly
        for (lane, timer) in self.keybeam_timers.iter_mut().enumerate() {
            if held_lanes[lane] {
                *timer = 1.0;
            } else if *timer > 0.0 {
                *timer = (*timer - (delta_ms / 120.0)).max(0.0);
            }
        }

        // Explosions update
        for exp in &mut self.explosions {
            exp.4 += delta_ms;
        }
        self.explosions.retain(|exp| exp.4 < 280.0);

        // Judgement popup
        if let Some((_, _, ref mut age)) = self.judge_popup {
            *age += delta_ms;
            if *age > 600.0 {
                self.judge_popup = None;
            }
        }

        if is_scratch_held {
            self.turntable_angle += delta_ms * 0.01;
        }
    }

    /// Complete arcade frame rendering
    pub fn render_frame(
        &mut self,
        style: PlayStyle,
        timeline: &Timeline,
        notes: &[crate::judge::PlayNote],
        now_ms: f64,
        scroll: &ScrollCalculator,
        judge_state: &crate::judge::JudgeState,
        held_lanes: &[bool; 20],
        chart_title: &str,
        chart_artist: &str,
        current_bpm: f64,
    ) {
        // 1. Dark background floor #0A0814
        self.canvas.clear(Color::from_hex(0x0A0814));

        let active_lanes = style.active_lanes();
        let is_double = style.is_double();

        // 2. Play area geometry
        let play_x = 40;
        let play_y = 32;
        let pillar_w = 12;

        let scratch_w = 72;
        let key_w = 44;

        // Calculate total play width
        let mut total_lanes_w = 0;
        for &l in &active_lanes {
            total_lanes_w += if l == 0 || l == 10 { scratch_w } else { key_w };
        }
        let center_pillar_w = if is_double { 24 } else { 0 };
        let play_w = pillar_w * 2 + total_lanes_w + center_pillar_w;

        let lift_pct = if scroll.lift_pct.is_finite() {
            scroll.lift_pct.clamp(0.0, 50.0)
        } else {
            0.0
        };
        let judge_y = 548 - (lift_pct * 4.0) as i32;
        let lane_h = judge_y - play_y;

        // Draw left and right frame pillars
        ProceduralTextures::draw_pillar(&mut self.canvas, play_x, play_y, pillar_w, 656);
        ProceduralTextures::draw_pillar(&mut self.canvas, play_x + play_w - pillar_w, play_y, pillar_w, 656);

        // Center pillar for double
        let mut lane_x_positions = [0i32; 20];
        let mut cur_x = play_x + pillar_w;

        for &lane in &active_lanes {
            if is_double && lane == 10 {
                // Draw 24px center pillar
                ProceduralTextures::draw_pillar(&mut self.canvas, cur_x, play_y, center_pillar_w, 656);
                cur_x += center_pillar_w;
            }

            let lw = if lane == 0 || lane == 10 { scratch_w } else { key_w };
            lane_x_positions[lane] = cur_x;

            // Lane background: #12101F (top) -> #1B1730 (bottom)
            let is_even = (lane % 2) == 0;
            let top_bg = if is_even { Color::from_hex(0x141224) } else { Color::from_hex(0x100E1C) };
            let bot_bg = if is_even { Color::from_hex(0x1D1934) } else { Color::from_hex(0x19152C) };
            self.canvas.fill_rect_vertical_gradient(cur_x, play_y, lw, lane_h, top_bg, bot_bg);

            // Subtle 1px lane divider line #2A2545 (alpha 60%)
            self.canvas.fill_rect(cur_x + lw - 1, play_y, 1, lane_h, Color::rgba(42, 37, 69, 150));

            cur_x += lw;
        }

        // Build per-frame cumulative scroll lookup once
        let scroll_cache = ScrollFrameCache::new(
            scroll,
            now_ms,
            &timeline.rows,
            timeline.stats.main_bpm_time,
            &timeline.stats,
            timeline.first_negative_bpm_time,
        );

        // 3. Draw measure lines
        for row in &timeline.rows {
            if row.is_measure_line {
                let dist = scroll_cache.distance(row.time_ms);
                let my = judge_y - dist;
                if my >= play_y && my <= judge_y {
                    self.canvas.fill_rect(
                        play_x + pillar_w,
                        my,
                        total_lanes_w + center_pillar_w,
                        1,
                        Color::rgba(255, 255, 255, 70), // 1px #FFFFFF alpha 28%
                    );
                }
            }
        }

        // 4. Draw notes (regular, LNs)
        // Group LNs to draw body before caps
        for note in notes {
            let lane = note.lane;
            if lane >= 20 {
                continue;
            }
            if note.kind == NoteKind::LongNoteStart {
                if let Some(end_id) = note.paired_end_id {
                    if end_id < notes.len() {
                        let end_note = &notes[end_id];
                        let d_start = scroll_cache.distance(note.time_ms);
                        let d_end = scroll_cache.distance(end_note.time_ms);

                        let y_start = judge_y - d_start;
                        let y_end = judge_y - d_end;

                        let clamped_y_start = y_start.min(judge_y).max(play_y);
                        let clamped_y_end = y_end.max(play_y).min(judge_y);

                        let lx = lane_x_positions[lane];
                        let lw = if lane == 0 || lane == 10 { scratch_w } else { key_w };
                        let l_color = ProceduralTextures::get_lane_color(style, lane);

                        let is_holding = held_lanes[lane];
                        ProceduralTextures::draw_ln_body(
                            &mut self.canvas,
                            lx,
                            clamped_y_end,
                            clamped_y_start,
                            lw,
                            l_color,
                            is_holding,
                        );
                    }
                }
            }

            // Draw note heads (if not judged)
            if !note.judged && note.kind != NoteKind::Invisible {
                let dist = scroll_cache.distance(note.time_ms);
                let ny = judge_y - dist;
                if ny >= play_y - 14 && ny <= judge_y + 14 {
                    let lx = lane_x_positions[lane];
                    let lw = if lane == 0 || lane == 10 { scratch_w } else { key_w };
                    let l_color = ProceduralTextures::get_lane_color(style, lane);

                    ProceduralTextures::draw_note(&mut self.canvas, lx, ny, lw, l_color);
                }
            }
        }

        // 5. Draw laser keybeams
        for &lane in &active_lanes {
            let timer = self.keybeam_timers[lane];
            if timer > 0.0 {
                let lx = lane_x_positions[lane];
                let lw = if lane == 0 || lane == 10 { scratch_w } else { key_w };
                let l_color = ProceduralTextures::get_lane_color(style, lane);
                ProceduralTextures::draw_keybeam(&mut self.canvas, lx, judge_y, play_y, lw, l_color, timer);
            }
        }

        // 6. Draw Judgement Line: height 4, #FFB347 with additive glow
        self.canvas.fill_rect(
            play_x + pillar_w,
            judge_y,
            total_lanes_w + center_pillar_w,
            4,
            Color::from_hex(0xFFB347),
        );
        self.canvas.fill_rect_additive(
            play_x + pillar_w,
            judge_y - 6,
            total_lanes_w + center_pillar_w,
            16,
            Color::rgba(255, 179, 71, 90),
        );

        // 7. Hit explosions (flares, expanding rings, sparks)
        for exp in &self.explosions {
            ProceduralTextures::draw_hit_explosion(&mut self.canvas, exp.0, exp.1, exp.2, exp.3, exp.4);
        }

        // 8. 3D Keycap housing below judgement line
        let key_housing_y = judge_y + 6;
        for &lane in &active_lanes {
            let lx = lane_x_positions[lane];
            let lw = if lane == 0 || lane == 10 { scratch_w } else { key_w };
            let l_color = ProceduralTextures::get_lane_color(style, lane);
            let is_pressed = held_lanes[lane];
            let is_scratch = lane == 0 || lane == 10;

            ProceduralTextures::draw_keycap(
                &mut self.canvas,
                lx,
                key_housing_y,
                lw,
                56,
                is_pressed,
                l_color,
                is_scratch,
            );
        }

        // 9. 50-step segmented life gauge
        let gauge_y = key_housing_y + 64;
        let gauge_w = total_lanes_w + center_pillar_w;
        ProceduralTextures::draw_gauge(&mut self.canvas, play_x + pillar_w, gauge_y, gauge_w, judge_state.gauge);

        // Digital gauge readout below bar
        let gauge_pct = judge_state.gauge.floor() as usize;
        let gauge_text = format!("게이지: {:>3}%", gauge_pct);
        self.font.draw_text(&mut self.canvas, play_x + pillar_w + 4, gauge_y + 18, &gauge_text, Color::from_hex(0xFFEFD0), 12.0);

        // 10. Judgement text popup & combo
        if let Some((grade, _, age_ms)) = self.judge_popup {
            let center_x = play_x + play_w / 2;
            let popup_y = judge_y - 120;

            let (grade_str, grad_top, _grad_bot) = match grade {
                JudgeGrade::PGreat => ("PGREAT", Color::from_hex(0xFFFFFF), Color::from_hex(0xFFC24A)),
                JudgeGrade::Great => ("GREAT", Color::from_hex(0xFFE9A0), Color::from_hex(0xF08A24)),
                JudgeGrade::Good => ("GOOD", Color::from_hex(0xD8FFB0), Color::from_hex(0x58C26A)),
                JudgeGrade::Bad => ("BAD", Color::from_hex(0xE8C4FF), Color::from_hex(0x9A52E0)),
                JudgeGrade::Poor | JudgeGrade::EmptyPoor => ("POOR", Color::from_hex(0xFFB0B8), Color::from_hex(0xD8344A)),
            };

            // Scale & fade animation
            let font_size = if age_ms < 80.0 { 30.0 } else { 24.0 };
            let text_w = (grade_str.len() as i32) * 16;
            let tx = center_x - text_w / 2;

            self.font.draw_text_with_outline(
                &mut self.canvas,
                tx,
                popup_y - 10,
                grade_str,
                grad_top,
                Color::from_hex(0x07060F),
                font_size,
            );

            // Draw combo below with spacious, clean separation
            if judge_state.combo > 0 {
                let combo_str = format!("{}", judge_state.combo);
                let combo_w = (combo_str.len() as i32) * 16;
                self.font.draw_text_with_outline(
                    &mut self.canvas,
                    center_x - combo_w / 2,
                    popup_y + 26,
                    &combo_str,
                    Color::from_hex(0xFFEFD0),
                    Color::from_hex(0x000000),
                    26.0,
                );
                self.font.draw_text(&mut self.canvas, center_x - 22, popup_y + 58, "COMBO", Color::from_hex(0xFFB347), 12.0);
            }
        }

        self.render_info_panel(
            style,
            play_x,
            play_y,
            play_w,
            scroll,
            judge_state,
            chart_title,
            chart_artist,
            current_bpm,
        );
        self.render_bga_and_controls(judge_state);
    }
}
