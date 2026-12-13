use crate::render::canvas::{Color, CANVAS_WIDTH};
use crate::render::VisualRenderer;

impl VisualRenderer {
    /// Renders standby screen with clean Korean instructions, perfectly centered for 1P player
    pub fn render_standby_screen(&mut self) {
        self.canvas.clear(Color::from_hex(0x0A0814));

        let center_x = (CANVAS_WIDTH / 2) as i32;

        // 1. Top Header & Primary Prompts (Center Aligned)
        self.font.draw_text_centered_with_outline(
            &mut self.canvas,
            center_x,
            140,
            "BMS PLAYER - RUST EDITION",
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
        let box_h = 186;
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
            "[ 조작 안내 ]",
            Color::from_hex(0xFFEFD0),
            15.0,
        );

        // Content Rows
        let label_x = box_x + 36;
        let val_x = box_x + 250;
        let mut row_y = box_y + 58;

        // Row 1: Hi-Speed / Note Distance
        self.font.draw_text(&mut self.canvas, label_x, row_y, "노트 간격 (하이스피드):", Color::from_hex(0xFFE066), 14.0);
        self.font.draw_text(&mut self.canvas, val_x, row_y, "[  /  ]   또는   1  /  2   (노트 스크롤 속도 조절)", Color::from_hex(0xFFF2AA), 14.0);
        row_y += 38;

        // Row 2: Autoplay
        self.font.draw_text(&mut self.canvas, label_x, row_y, "오토플레이:", Color::from_hex(0xFFA040), 14.0);
        self.font.draw_text(&mut self.canvas, val_x, row_y, "항상 켜져 있어 차트가 자동으로 연주됩니다", Color::from_hex(0xFFE2C2), 14.0);

        // Bottom Divider & Help Tip
        self.canvas.fill_rect(box_x + 20, box_y + 134, box_w - 40, 1, Color::from_hex(0x2C264D));
        self.font.draw_text_centered(
            &mut self.canvas,
            center_x,
            box_y + 150,
            "※ 화면 아무 곳이나 마우스로 클릭하면 BMS 차트 파일 열기 창이 열립니다",
            Color::from_hex(0x58C26A),
            13.0,
        );
    }
}
