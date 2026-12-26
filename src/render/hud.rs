use crate::bms::style::PlayStyle;
use crate::render::canvas::Color;
use crate::render::VisualRenderer;
use crate::scroll::ScrollCalculator;

impl VisualRenderer {
    pub(super) fn render_info_panel(
        &mut self,
        style: PlayStyle,
        play_x: i32,
        play_y: i32,
        play_w: i32,
        scroll: &ScrollCalculator,
        judge_state: &crate::judge::JudgeState,
        chart_title: &str,
        chart_artist: &str,
        current_bpm: f64,
    ) {
        // 11. Right Information Panels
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
        let safe_bpm = if current_bpm.is_finite() { current_bpm } else { 0.0 };
        let bpm_str = format!("BPM {:>3.0}", safe_bpm);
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
        let max_ex = judge_state.n.saturating_mul(2);
        let ex_max_str = format!("/ {:05}", max_ex);
        self.font.draw_text(&mut self.canvas, info_x + 105, py + 4, &ex_max_str, Color::from_hex(0x9A93B8), 13.0);
        py += 30;

        // Rate
        let rate = if max_ex > 0 {
            let r = (judge_state.ex_score as f64 / max_ex as f64) * 100.0;
            if r.is_finite() { r.clamp(0.0, 100.0) } else { 0.0 }
        } else {
            0.0
        };
        let rate_str = format!("달성률 {:>6.2}%", rate);
        self.font.draw_text(&mut self.canvas, info_x + 16, py, &rate_str, Color::from_hex(0xFFEFD0), 14.0);
        py += 20;

        // Rate horizontal bar
        let bar_w = info_w - 32;
        self.canvas.fill_rect(info_x + 16, py, bar_w, 4, Color::from_hex(0x1B1730));
        let filled_bar = ((rate / 100.0) * bar_w as f64).clamp(0.0, bar_w as f64) as i32;
        self.canvas.fill_rect(info_x + 16, py, filled_bar, 4, Color::from_hex(0xFFB347));
        py += 24;

        // Divider
        self.canvas.fill_rect(info_x + 16, py, info_w - 32, 1, Color::from_hex(0x2A2445));
        py += 14;

        // 4. Judgement breakdown table (UI is Korean, judgements keep English abbreviations)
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

        // 6. 하이스피드 (노트 간격 배속)
        let hs_str = format!("노트 간격: x{:.2}", scroll.high_speed);
        self.font.draw_text(&mut self.canvas, info_x + 16, py, &hs_str, Color::from_hex(0xFFEFD0), 13.0);
    }

    pub(super) fn render_bga_and_controls(&mut self, judge_state: &crate::judge::JudgeState) {
        // 12. BGA Frame (x=760, y=40, 480x480)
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

        // Miss BGA red pulse on miss
        if judge_state.miss_bga_timer_ms.is_finite() && judge_state.miss_bga_timer_ms > 0.0 {
            let miss_alpha = ((judge_state.miss_bga_timer_ms / 500.0) * 80.0).clamp(0.0, 255.0) as u8;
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
}
