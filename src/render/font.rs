// Crisp font and ghost-digit digital readout engine
// Supports TrueType font rendering (Malgun Gothic) for full Korean & Unicode support

use crate::render::canvas::{Canvas, Color};
use std::fs;
use std::path::Path;

pub struct FontRenderer {
    font: Option<fontdue::Font>,
}

impl FontRenderer {
    pub fn new() -> Self {
        let font_paths = [
            "C:\\Windows\\Fonts\\malgun.ttf",
            "C:\\Windows\\Fonts\\malgunbd.ttf",
            "C:\\Windows\\Fonts\\gulim.ttc",
            "C:\\Windows\\Fonts\\arial.ttf",
        ];

        let mut loaded_font = None;
        for path_str in font_paths {
            let p = Path::new(path_str);
            if p.is_file() {
                if let Ok(bytes) = fs::read(p) {
                    if let Ok(f) = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()) {
                        loaded_font = Some(f);
                        break;
                    }
                }
            }
        }

        Self { font: loaded_font }
    }
}

impl Default for FontRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl FontRenderer {

    /// Renders text with TrueType font rasterization if available, fallback to 5x7 bitmap
    pub fn draw_text(
        &self,
        canvas: &mut Canvas,
        x: i32,
        y: i32,
        text: &str,
        color: Color,
        size_pt: f32,
    ) {
        if !size_pt.is_finite() || size_pt <= 0.0 {
            return;
        }
        if let Some(ref font) = self.font {
            let mut cur_x = x as f32;
            let baseline = y as f32 + size_pt * 0.85;

            for ch in text.chars() {
                if ch == ' ' {
                    cur_x += size_pt * 0.45;
                    continue;
                }
                if ch == '\n' {
                    break;
                }

                let (metrics, bitmap) = font.rasterize(ch, size_pt);
                let gx = cur_x + metrics.xmin as f32;
                let gy = baseline - metrics.ymin as f32 - metrics.height as f32;

                for row in 0..metrics.height {
                    for col in 0..metrics.width {
                        let alpha = bitmap[row * metrics.width + col];
                        if alpha > 0 {
                            let px = (gx + col as f32) as i32;
                            let py = (gy + row as f32) as i32;
                            let blended_alpha = ((color.a as u32 * alpha as u32) / 255) as u8;
                            canvas.blend_pixel_alpha(
                                px,
                                py,
                                Color::rgba(color.r, color.g, color.b, blended_alpha),
                            );
                        }
                    }
                }

                cur_x += metrics.advance_width + 1.0;
            }
        } else {
            // Fallback to basic ASCII
            let scale = (size_pt / 10.0).round().max(1.0) as i32;
            Self::draw_ascii_fallback(canvas, x, y, text, color, scale);
        }
    }

    /// Renders text with a 1px dark outline for contrast
    pub fn draw_text_with_outline(
        &self,
        canvas: &mut Canvas,
        x: i32,
        y: i32,
        text: &str,
        color: Color,
        outline_color: Color,
        size_pt: f32,
    ) {
        for dx in -1..=1 {
            for dy in -1..=1 {
                if dx != 0 || dy != 0 {
                    self.draw_text(canvas, x + dx, y + dy, text, outline_color, size_pt);
                }
            }
        }
        self.draw_text(canvas, x, y, text, color, size_pt);
    }

    /// Measures the pixel width of rendered text
    pub fn measure_text_width(&self, text: &str, size_pt: f32) -> i32 {
        if !size_pt.is_finite() || size_pt <= 0.0 {
            return 0;
        }
        if let Some(ref font) = self.font {
            let mut width = 0.0f32;
            for ch in text.chars() {
                if ch == ' ' {
                    width += size_pt * 0.45;
                    continue;
                }
                if ch == '\n' {
                    break;
                }
                let (metrics, _) = font.rasterize(ch, size_pt);
                width += metrics.advance_width + 1.0;
            }
            width.ceil() as i32
        } else {
            let scale = (size_pt / 10.0).round().max(1.0) as i32;
            (text.chars().count() as i32) * (6 * scale)
        }
    }

    /// Renders text horizontally centered at center_x
    pub fn draw_text_centered(
        &self,
        canvas: &mut Canvas,
        center_x: i32,
        y: i32,
        text: &str,
        color: Color,
        size_pt: f32,
    ) {
        let w = self.measure_text_width(text, size_pt);
        self.draw_text(canvas, center_x - w / 2, y, text, color, size_pt);
    }

    /// Renders text horizontally centered with outline at center_x
    pub fn draw_text_centered_with_outline(
        &self,
        canvas: &mut Canvas,
        center_x: i32,
        y: i32,
        text: &str,
        color: Color,
        outline_color: Color,
        size_pt: f32,
    ) {
        let w = self.measure_text_width(text, size_pt);
        self.draw_text_with_outline(canvas, center_x - w / 2, y, text, color, outline_color, size_pt);
    }

    /// Draws a fixed-digit numeric counter with anti-aliased TrueType font and ghost leading zeros
    pub fn draw_digital_counter(
        &self,
        canvas: &mut Canvas,
        x: i32,
        y: i32,
        value: usize,
        total_digits: usize,
        size_pt: f32,
        active_color: Color,
    ) {
        let val_str = format!("{}", value);
        let active_len = val_str.len();
        let ghost_count = total_digits.saturating_sub(active_len);

        let digit_step = (size_pt * 0.62).round().max(8.0);
        let ghost_color = Color::rgba(95, 85, 135, 100);

        let mut cur_x = x as f32;

        for _ in 0..ghost_count {
            self.draw_text(canvas, cur_x as i32, y, "0", ghost_color, size_pt);
            cur_x += digit_step;
        }

        for ch in val_str.chars() {
            let s = ch.to_string();
            self.draw_text(canvas, cur_x as i32, y, &s, active_color, size_pt);
            cur_x += digit_step;
        }
    }

    // 5x7 standard bitmap font glyphs for digits 0-9
    const DIGITS_5X7: [&'static [u8; 7]; 10] = [
        &[0x1F, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1F], // 0
        &[0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E], // 1
        &[0x1F, 0x01, 0x01, 0x1F, 0x10, 0x10, 0x1F], // 2
        &[0x1F, 0x01, 0x01, 0x1F, 0x01, 0x01, 0x1F], // 3
        &[0x11, 0x11, 0x11, 0x1F, 0x01, 0x01, 0x01], // 4
        &[0x1F, 0x10, 0x10, 0x1F, 0x01, 0x01, 0x1F], // 5
        &[0x1F, 0x10, 0x10, 0x1F, 0x11, 0x11, 0x1F], // 6
        &[0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08], // 7
        &[0x1F, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x1F], // 8
        &[0x1F, 0x11, 0x11, 0x1F, 0x01, 0x01, 0x1F], // 9
    ];

    /// Draws a fixed-digit numeric counter with inactive ghost leading zeros
    pub fn draw_digital_number(
        canvas: &mut Canvas,
        x: i32,
        y: i32,
        value: usize,
        total_digits: usize,
        scale: i32,
    ) {
        let val_str = format!("{}", value);
        let active_len = val_str.len();
        let ghost_count = total_digits.saturating_sub(active_len);

        let char_w = (5 * scale) + (2 * scale);
        let active_c = Color::from_hex(0xFFEFD0);
        let glow_c = Color::rgba(255, 179, 71, 70);

        let mut cur_x = x;

        // Space padding instead of solid rectangle to eliminate tofu boxes
        for _ in 0..ghost_count {
            cur_x += char_w;
        }

        for ch in val_str.chars() {
            if let Some(digit) = ch.to_digit(10) {
                Self::draw_5x7_glyph(canvas, cur_x, y, digit as usize, glow_c, scale);
                Self::draw_5x7_glyph(canvas, cur_x, y, digit as usize, active_c, scale);
            }
            cur_x += char_w;
        }
    }

    fn draw_5x7_glyph(
        canvas: &mut Canvas,
        x: i32,
        y: i32,
        digit: usize,
        color: Color,
        scale: i32,
    ) {
        if digit >= 10 {
            return;
        }
        let rows = Self::DIGITS_5X7[digit];
        for (r_idx, &row) in rows.iter().enumerate() {
            for c_idx in 0..5 {
                if (row & (0x10 >> c_idx)) != 0 {
                    canvas.fill_rect(
                        x + (c_idx as i32) * scale,
                        y + (r_idx as i32) * scale,
                        scale,
                        scale,
                        color,
                    );
                }
            }
        }
    }

    fn draw_ascii_fallback(canvas: &mut Canvas, x: i32, y: i32, text: &str, color: Color, scale: i32) {
        if scale <= 0 {
            return;
        }
        let mut cur_x = x;
        let char_w = (5 * scale) + (2 * scale);

        for ch in text.chars() {
            match ch {
                '0'..='9' => {
                    if let Some(d) = ch.to_digit(10) {
                        Self::draw_5x7_glyph(canvas, cur_x, y, d as usize, color, scale);
                    }
                }
                ':' => {
                    canvas.fill_rect(cur_x + 2 * scale, y + scale, scale, scale, color);
                    canvas.fill_rect(cur_x + 2 * scale, y + 4 * scale, scale, scale, color);
                }
                '.' => {
                    canvas.fill_rect(cur_x + 2 * scale, y + 5 * scale, scale, scale, color);
                }
                '/' => {
                    for i in 0..5 {
                        canvas.fill_rect(cur_x + (4 - i) * scale, y + (i + 1) * scale, scale, scale, color);
                    }
                }
                '-' => {
                    canvas.fill_rect(cur_x + scale, y + 3 * scale, 3 * scale, scale, color);
                }
                '+' => {
                    canvas.fill_rect(cur_x + scale, y + 3 * scale, 3 * scale, scale, color);
                    canvas.fill_rect(cur_x + 2 * scale, y + 2 * scale, scale, 3 * scale, color);
                }
                '%' => {
                    canvas.fill_rect(cur_x, y, scale, scale, color);
                    canvas.fill_rect(cur_x + 4 * scale, y + 5 * scale, scale, scale, color);
                    for i in 0..5 {
                        canvas.fill_rect(cur_x + (4 - i) * scale, y + (i + 1) * scale, scale, scale, color);
                    }
                }
                _ => {
                    Self::draw_letter_5x7(canvas, cur_x, y, ch.to_ascii_uppercase(), color, scale);
                }
            }
            cur_x += char_w;
        }
    }

    fn draw_letter_5x7(canvas: &mut Canvas, x: i32, y: i32, ch: char, color: Color, scale: i32) {
        let pattern: [u8; 7] = match ch {
            'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
            'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
            'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
            'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
            'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
            'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
            'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
            'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
            'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
            'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
            'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
            'M' => [0x11, 0x1B, 0x15, 0x11, 0x11, 0x11, 0x11],
            'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
            'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
            'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
            'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
            'S' => [0x0E, 0x11, 0x10, 0x0E, 0x01, 0x11, 0x0E],
            'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
            'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
            'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
            'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
            'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
            'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
            'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
            _ => [0, 0, 0, 0, 0, 0, 0],
        };

        for (r_idx, &row) in pattern.iter().enumerate() {
            for c_idx in 0..5 {
                if (row & (0x10 >> c_idx)) != 0 {
                    canvas.fill_rect(
                        x + (c_idx as i32) * scale,
                        y + (r_idx as i32) * scale,
                        scale,
                        scale,
                        color,
                    );
                }
            }
        }
    }
}
