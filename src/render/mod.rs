pub mod bga;
pub mod canvas;
pub mod font;
pub mod procedural;

use crate::bms::parser::NoteKind;
use crate::bms::style::PlayStyle;
use crate::judge::{JudgeGrade, TimingIndicator};
use crate::options::LaneOption;
use crate::render::bga::BgaPlayer;
use crate::render::canvas::{Canvas, Color, CANVAS_HEIGHT, CANVAS_WIDTH};
use crate::render::font::FontRenderer;
use crate::render::procedural::ProceduralTextures;
use crate::scroll::ScrollCalculator;
use crate::timing::Timeline;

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
        self.explosions.push((cx, cy, grade, color, 0.0));
    }

    pub fn trigger_judge_popup(&mut self, grade: JudgeGrade, timing: TimingIndicator) {
        self.judge_popup = Some((grade, timing, 0.0));
        self.combo_anim_ms = 0.0;
    }

    pub fn update_animations(&mut self, delta_ms: f32, is_scratch_held: bool, held_lanes: &[bool; 20]) {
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

    /// Complete arcade frame rendering adhering strictly to spec/14-visual-design.md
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
        autoplay: bool,
        auto_replay: bool,
        lane_option: LaneOption,
    ) {
        // 1. Dark background floor #0A0814
        self.canvas.clear(Color::from_hex(0x0A0814));

        let active_lanes = style.active_lanes();
        let is_double = style.is_double();

        // 2. Play area geometry (spec/14 section 2)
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

        let judge_y = 548 - (scroll.lift_pct * 4.0) as i32;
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

        // 3. Draw measure lines
        for row in &timeline.rows {
            if row.is_measure_line {
                let dist = scroll.compute_distance(
                    row.time_ms,
                    now_ms,
                    &timeline.rows,
                    timeline.stats.main_bpm_time,
                    &timeline.stats,
                    timeline.first_negative_bpm_time,
                );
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
            if note.kind == NoteKind::LongNoteStart {
                if let Some(end_id) = note.paired_end_id {
                    if end_id < notes.len() {
                        let end_note = &notes[end_id];
                        let d_start = scroll.compute_distance(
                            note.time_ms,
                            now_ms,
                            &timeline.rows,
                            timeline.stats.main_bpm_time,
                            &timeline.stats,
                            timeline.first_negative_bpm_time,
                        );
                        let d_end = scroll.compute_distance(
                            end_note.time_ms,
                            now_ms,
                            &timeline.rows,
                            timeline.stats.main_bpm_time,
                            &timeline.stats,
                            timeline.first_negative_bpm_time,
                        );

                        let y_start = judge_y - d_start;
                        let y_end = judge_y - d_end;

                        let clamped_y_start = y_start.min(judge_y).max(play_y);
                        let clamped_y_end = y_end.max(play_y).min(judge_y);

                        let lane = note.lane;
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
                let dist = scroll.compute_distance(
                    note.time_ms,
                    now_ms,
                    &timeline.rows,
                    timeline.stats.main_bpm_time,
                    &timeline.stats,
                    timeline.first_negative_bpm_time,
                );
                let ny = judge_y - dist;
                if ny >= play_y - 14 && ny <= judge_y + 14 {
                    let lane = note.lane;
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

        // 6. Draw Judgement Line: height 4, #FFB347 with additive glow (spec/14 section 3.4)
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

        // 9. 50-step segmented life gauge (spec/14 section 9)
        let gauge_y = key_housing_y + 64;
        let gauge_w = total_lanes_w + center_pillar_w;
        ProceduralTextures::draw_gauge(&mut self.canvas, play_x + pillar_w, gauge_y, gauge_w, judge_state.gauge);

        // Digital gauge readout below bar
        let gauge_pct = judge_state.gauge.floor() as usize;
        let gauge_text = format!("게이지: {:>3}%", gauge_pct);
        self.font.draw_text(&mut self.canvas, play_x + pillar_w + 4, gauge_y + 18, &gauge_text, Color::from_hex(0xFFEFD0), 12.0);

        // 10. Judgement text popup & combo (spec/14 section 7)
        if let Some((grade, timing, age_ms)) = self.judge_popup {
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

            // FAST / SLOW badge
            if grade != JudgeGrade::PGreat && !autoplay {
                let (badge_str, badge_c) = match timing {
                    TimingIndicator::Fast => ("FAST", Color::from_hex(0x8FD3FF)),
                    TimingIndicator::Slow => ("SLOW", Color::from_hex(0xFF9E7A)),
                };
                self.font.draw_text(&mut self.canvas, center_x - 14, popup_y - 32, badge_str, badge_c, 12.0);
            }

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

        // 11. Right Information Panels (spec/14 section 8)
        let info_x = play_x + play_w + 28;
        let info_w = 260;

        // Panel background with dot-grid border
        self.canvas.fill_rect_vertical_gradient(
            info_x,
            play_y,
            info_w,
            656,
            Color::from_hex(0x15122A),
            Color::from_hex(0x0F0D20),
        );
        self.canvas.draw_rect_outline(info_x, play_y, info_w, 656, Color::from_hex(0x4A4468));

        let mut py = play_y + 18;

        // 1. Track title & artist (rendered with Malgun Gothic anti-aliased font)
        self.font.draw_text_with_outline(&mut self.canvas, info_x + 16, py, chart_title, Color::from_hex(0xFFEFD0), Color::from_hex(0x000000), 17.0);
        py += 26;
        self.font.draw_text_with_outline(&mut self.canvas, info_x + 16, py, chart_artist, Color::from_hex(0x9A93B8), Color::from_hex(0x000000), 13.0);
        py += 26;

        // Divider
        self.canvas.fill_rect(info_x + 16, py, info_w - 32, 1, Color::from_hex(0x2A2445));
        py += 14;

        // 2. Style badge & BPM
        let style_name = match style {
            PlayStyle::Style5Key | PlayStyle::Style10Key => "5키 모드",
            PlayStyle::Style7Key | PlayStyle::Style14Key => "7키 모드",
            PlayStyle::Style9ButtonStandard | PlayStyle::Style9ButtonBme => "9버튼 모드",
        };
        self.font.draw_text(&mut self.canvas, info_x + 16, py, style_name, Color::from_hex(0xFFB347), 13.0);
        let bpm_str = format!("BPM {:>3.0}", current_bpm);
        self.font.draw_text(&mut self.canvas, info_x + 130, py, &bpm_str, Color::from_hex(0xFFEFD0), 13.0);
        py += 24;

        // Divider
        self.canvas.fill_rect(info_x + 16, py, info_w - 32, 1, Color::from_hex(0x2A2445));
        py += 14;

        // 3. Score & Progress section
        let processed_notes = judge_state.counts.pgreat
            + judge_state.counts.great
            + judge_state.counts.good
            + judge_state.counts.bad
            + judge_state.counts.poor;
        let progress_str = format!("노트: {} / {}", processed_notes, judge_state.n);

        self.font.draw_text(&mut self.canvas, info_x + 16, py, "EX 점수", Color::from_hex(0x9A93B8), 13.0);
        self.font.draw_text(&mut self.canvas, info_x + 120, py, &progress_str, Color::from_hex(0x8FD3FF), 12.0);
        py += 18;
        self.font.draw_digital_counter(&mut self.canvas, info_x + 16, py, judge_state.ex_score, 5, 20.0, Color::from_hex(0xFFEFD0));
        let max_ex = judge_state.n * 2;
        let ex_max_str = format!("/ {:05}", max_ex);
        self.font.draw_text(&mut self.canvas, info_x + 105, py + 4, &ex_max_str, Color::from_hex(0x9A93B8), 13.0);
        py += 30;

        // Rate
        let rate = if max_ex > 0 {
            (judge_state.ex_score as f64 / max_ex as f64) * 100.0
        } else {
            0.0
        };
        let rate_str = format!("달성률 {:>6.2}%", rate);
        self.font.draw_text(&mut self.canvas, info_x + 16, py, &rate_str, Color::from_hex(0xFFEFD0), 14.0);
        py += 20;

        // Rate horizontal bar
        let bar_w = info_w - 32;
        self.canvas.fill_rect(info_x + 16, py, bar_w, 4, Color::from_hex(0x1B1730));
        let filled_bar = ((rate / 100.0) * bar_w as f64) as i32;
        self.canvas.fill_rect(info_x + 16, py, filled_bar, 4, Color::from_hex(0xFFB347));
        py += 24;

        // Divider
        self.canvas.fill_rect(info_x + 16, py, info_w - 32, 1, Color::from_hex(0x2A2445));
        py += 14;

        // 4. Judgement breakdown table (spec/14 section 0: UI is Korean, judgements keep English abbreviations)
        let judge_rows = [
            ("PGREAT", judge_state.counts.pgreat, Color::from_hex(0xFFC24A)),
            ("GREAT", judge_state.counts.great, Color::from_hex(0xF08A24)),
            ("GOOD", judge_state.counts.good, Color::from_hex(0x58C26A)),
            ("BAD", judge_state.counts.bad, Color::from_hex(0x9A52E0)),
            ("POOR", judge_state.counts.poor, Color::from_hex(0xD8344A)),
            ("EMPTY", judge_state.counts.empty_poor, Color::from_hex(0x808080)),
        ];

        for (label, count, col) in judge_rows {
            self.font.draw_text(&mut self.canvas, info_x + 16, py, label, col, 13.0);
            self.font.draw_digital_counter(&mut self.canvas, info_x + 115, py, count, 5, 13.0, Color::from_hex(0xFFEFD0));
            py += 20;
        }
        py += 10;

        // Divider
        self.canvas.fill_rect(info_x + 16, py, info_w - 32, 1, Color::from_hex(0x2A2445));
        py += 14;

        // 5. Combo & Breaks
        let combo_stat_str = format!("최대 콤보: {:>4}", judge_state.max_combo);
        self.font.draw_text(&mut self.canvas, info_x + 16, py, &combo_stat_str, Color::from_hex(0xFFEFD0), 13.0);
        py += 20;
        let breaks_str = format!("콤보 끊김: {:>4}", judge_state.combo_breaks);
        self.font.draw_text(&mut self.canvas, info_x + 16, py, &breaks_str, Color::from_hex(0x9A93B8), 13.0);
        py += 24;

        // Divider
        self.canvas.fill_rect(info_x + 16, py, info_w - 32, 1, Color::from_hex(0x2A2445));
        py += 14;

        // 6. Speed & Lock mode (노트 간격 배속)
        let hs_str = format!("노트 간격: x{:.2}", scroll.high_speed);
        self.font.draw_text(&mut self.canvas, info_x + 16, py, &hs_str, Color::from_hex(0xFFEFD0), 13.0);
        py += 20;
        let lock_str = match scroll.lock_mode {
            crate::scroll::SpeedLockMode::None => "배속 고정: 끔",
            crate::scroll::SpeedLockMode::Max => "배속 고정: 최대",
            crate::scroll::SpeedLockMode::Min => "배속 고정: 최소",
            crate::scroll::SpeedLockMode::MainNotes => "배속 고정: 주요 노트",
            crate::scroll::SpeedLockMode::MainTime => "배속 고정: 주요 시간",
            crate::scroll::SpeedLockMode::RegularSpeed => "배속 고정: 일정 속도",
        };
        self.font.draw_text(&mut self.canvas, info_x + 16, py, lock_str, Color::from_hex(0x9A93B8), 13.0);
        py += 26;

        // Status badges at bottom right of info panel
        if autoplay {
            self.canvas.fill_rect(info_x + 16, py, 96, 20, Color::from_hex(0xFFB347));
            self.font.draw_text(&mut self.canvas, info_x + 20, py + 3, "자동 재생", Color::from_hex(0x0A0814), 12.0);
        } else {
            self.canvas.draw_rect_outline(info_x + 16, py, 96, 20, Color::from_hex(0x4A4468));
            self.font.draw_text(&mut self.canvas, info_x + 20, py + 3, "수동 플레이", Color::from_hex(0x9A93B8), 12.0);
        }

        if auto_replay {
            self.canvas.fill_rect(info_x + 120, py, 110, 20, Color::from_hex(0x58C26A));
            self.font.draw_text(&mut self.canvas, info_x + 124, py + 3, "자동 리플레이", Color::from_hex(0x0A0814), 12.0);
        } else {
            self.canvas.draw_rect_outline(info_x + 120, py, 110, 20, Color::from_hex(0x4A4468));
            self.font.draw_text(&mut self.canvas, info_x + 124, py + 3, "리플레이 끔", Color::from_hex(0x9A93B8), 12.0);
        }
        py += 26;

        if judge_state.legacy_ln_mode {
            self.font.draw_text(&mut self.canvas, info_x + 16, py + 3, "롱노트: 레거시 모드", Color::from_hex(0x8FD3FF), 12.0);
        } else {
            self.font.draw_text(&mut self.canvas, info_x + 16, py + 3, "롱노트: 신규 모드", Color::from_hex(0xE2487D), 12.0);
        }
        py += 22;

        if lane_option != LaneOption::Off {
            let opt_name = match lane_option {
                LaneOption::Mirror => "옵션: 미러",
                LaneOption::Random => "옵션: 랜덤",
                LaneOption::Rotate => "옵션: 로테이트",
                LaneOption::Cross => "옵션: 크로스",
                LaneOption::CrossRotate => "옵션: 크로스+로테이트",
                LaneOption::Split => "옵션: 스플릿",
                LaneOption::OddEven => "옵션: 홀짝",
                LaneOption::Spread => "옵션: 스프레드",
                LaneOption::Off => "",
            };
            self.font.draw_text(&mut self.canvas, info_x + 16, py, opt_name, Color::from_hex(0xFFD35C), 13.0);
        }

        // 12. BGA Frame (x=760, y=40, 480x480) (spec/14 section 10)
        let bga_x: i32 = 760;
        let bga_y: i32 = 40;
        let bga_size: i32 = 480;

        self.bga.update();

        if let Some(frame) = self.bga.frame_data() {
            self.canvas.blit_rgba(bga_x, bga_y, bga_size as usize, bga_size as usize, frame);
        } else {
            self.canvas.fill_rect(bga_x, bga_y, bga_size, bga_size, Color::from_hex(0x000000));
            self.font.draw_text(
                &mut self.canvas,
                bga_x + bga_size / 2 - 40,
                bga_y + bga_size / 2 - 8,
                "BGA 준비 중",
                Color::from_hex(0x3A3455),
                14.0,
            );
        }

        self.canvas.draw_rect_outline(bga_x, bga_y, bga_size, bga_size, Color::from_hex(0x4A4468));
        self.canvas.draw_rect_outline(bga_x + 2, bga_y + 2, bga_size - 4, bga_size - 4, Color::from_hex(0x1C1932));

        // Miss BGA red pulse on miss (spec/06 section 2 & spec/09 section 6)
        if judge_state.miss_bga_timer_ms > 0.0 {
            let miss_alpha = ((judge_state.miss_bga_timer_ms / 500.0) * 80.0) as u8;
            self.canvas.fill_rect_additive(
                bga_x,
                bga_y,
                bga_size,
                bga_size,
                Color::rgba(226, 72, 125, miss_alpha),
            );
        }

        // 13. [다른 BMS 불러오기] 버튼 (x=760, y=530, w=480, h=40)
        let btn_x = 760;
        let btn_y = 530;
        let btn_w = 480;
        let btn_h = 40;

        self.canvas.fill_rect(btn_x, btn_y, btn_w, btn_h, Color::from_hex(0x1C1834));
        self.canvas.draw_rect_outline(btn_x, btn_y, btn_w, btn_h, Color::from_hex(0x5A5285));
        self.canvas.draw_rect_outline(btn_x + 1, btn_y + 1, btn_w - 2, btn_h - 2, Color::from_hex(0x2E2752));

        self.font.draw_text_with_outline(
            &mut self.canvas,
            btn_x + 85,
            btn_y + 12,
            "[열기] 다른 BMS 차트 불러오기 (클릭 / 드롭)",
            Color::from_hex(0xFFEFD0),
            Color::from_hex(0x000000),
            14.0,
        );
    }

    /// Renders standby screen with clean Korean instructions, perfectly centered for 1P player
    pub fn render_standby_screen(&mut self) {
        self.canvas.clear(Color::from_hex(0x0A0814));

        let center_x = (CANVAS_WIDTH / 2) as i32;

        // 1. Top Header & Primary Prompts (Center Aligned)
        self.font.draw_text_centered_with_outline(
            &mut self.canvas,
            center_x,
            140,
            "BMS PLAYER - CLEAN-ROOM EDITION",
            Color::from_hex(0xFFC24A),
            Color::from_hex(0x000000),
            20.0,
        );

        self.font.draw_text_centered_with_outline(
            &mut self.canvas,
            center_x,
            180,
            "화면 클릭(파일 열기) 또는 BMS 차트 파일을 드래그 & 드롭하세요",
            Color::from_hex(0xFFFFFF),
            Color::from_hex(0x000000),
            18.0,
        );

        self.font.draw_text_centered_with_outline(
            &mut self.canvas,
            center_x,
            218,
            "또는 SPACE / D 키로 데모 차트 플레이",
            Color::from_hex(0x9E97C2),
            Color::from_hex(0x000000),
            14.0,
        );

        // 2. Centered Operation Card for 1P Keyboard
        let box_w = 720;
        let box_h = 320;
        let box_x = center_x - box_w / 2;
        let box_y = 270;

        // Card background & double neon borders
        self.canvas.fill_rect_vertical_gradient(
            box_x,
            box_y,
            box_w,
            box_h,
            Color::from_hex(0x15122B),
            Color::from_hex(0x0E0B1E),
        );
        self.canvas.draw_rect_outline(box_x, box_y, box_w, box_h, Color::from_hex(0x564C82));
        self.canvas.draw_rect_outline(box_x + 1, box_y + 1, box_w - 2, box_h - 2, Color::from_hex(0x282245));

        // Header Title Bar
        self.canvas.fill_rect(box_x + 2, box_y + 2, box_w - 4, 38, Color::from_hex(0x211C3D));
        self.canvas.fill_rect(box_x + 2, box_y + 40, box_w - 4, 1, Color::from_hex(0x564C82));
        self.font.draw_text_centered(
            &mut self.canvas,
            center_x,
            box_y + 11,
            "[ 조작 안내 - 1P 건반 플레이어 배치 ]",
            Color::from_hex(0xFFEFD0),
            15.0,
        );

        // Content Rows (1P Exclusive, spacious, highly legible)
        let label_x = box_x + 36;
        let val_x = box_x + 210;
        let mut row_y = box_y + 58;

        // Row 1: 1P Keys
        self.font.draw_text(&mut self.canvas, label_x, row_y, "1P 건반 (7건반):", Color::from_hex(0x8FD3FF), 14.0);
        self.font.draw_text(&mut self.canvas, val_x, row_y, "Z ,   S ,   X ,   D ,   C ,   F ,   V", Color::from_hex(0xFFFFFF), 15.0);
        row_y += 38;

        // Row 2: Scratch
        self.font.draw_text(&mut self.canvas, label_x, row_y, "스크래치:", Color::from_hex(0xFF8A98), 14.0);
        self.font.draw_text(&mut self.canvas, val_x, row_y, "LShift (왼쪽 쉬프트)", Color::from_hex(0xFFD6DC), 14.0);
        row_y += 38;

        // Row 3: Hi-Speed / Note Distance ([ / ])
        self.font.draw_text(&mut self.canvas, label_x, row_y, "노트 간격 (하이스피드):", Color::from_hex(0xFFE066), 14.0);
        self.font.draw_text(&mut self.canvas, val_x, row_y, "[  /  ]  (노트 스크롤 속도 조절)", Color::from_hex(0xFFF2AA), 14.0);
        row_y += 38;

        // Row 4: Play Controls
        self.font.draw_text(&mut self.canvas, label_x, row_y, "재생 제어:", Color::from_hex(0xFFA040), 14.0);
        self.font.draw_text(&mut self.canvas, val_x, row_y, "SPACE: 재시작   |   F7: 자동 리플레이   |   F10: 오토플레이", Color::from_hex(0xFFE2C2), 13.5);
        row_y += 38;

        // Row 5: Utilities
        self.font.draw_text(&mut self.canvas, label_x, row_y, "마디 및 편의:", Color::from_hex(0xB5A8E0), 14.0);
        self.font.draw_text(&mut self.canvas, val_x, row_y, "↑/↓: 1마디  |  Shift+↑/↓ (PgUp/Dn): 4마디  |  F9: 랜덤", Color::from_hex(0xDED7F5), 13.5);

        // Bottom Divider & Help Tip
        self.canvas.fill_rect(box_x + 20, box_y + 268, box_w - 40, 1, Color::from_hex(0x2C264D));
        self.font.draw_text_centered(
            &mut self.canvas,
            center_x,
            box_y + 282,
            "※ 화면 아무 곳이나 마우스로 클릭하면 BMS 차트 파일 열기 창이 열립니다",
            Color::from_hex(0x58C26A),
            13.0,
        );
    }
}
