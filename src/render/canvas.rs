// 1280x720 Virtual RGBA Canvas with Alpha and Additive Blending

pub const CANVAS_WIDTH: usize = 1280;
pub const CANVAS_HEIGHT: usize = 720;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub fn from_hex(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as u8,
            g: ((hex >> 8) & 0xFF) as u8,
            b: (hex & 0xFF) as u8,
            a: 255,
        }
    }

    pub fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
        let r = (self.r as f32 + (other.r as f32 - self.r as f32) * t) as u8;
        let g = (self.g as f32 + (other.g as f32 - self.g as f32) * t) as u8;
        let b = (self.b as f32 + (other.b as f32 - self.b as f32) * t) as u8;
        let a = (self.a as f32 + (other.a as f32 - self.a as f32) * t) as u8;
        Self { r, g, b, a }
    }
}

pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub buffer: Vec<u8>, // RGBA 4 bytes per pixel
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        let len = width
            .checked_mul(height)
            .and_then(|n| n.checked_mul(4))
            .expect("Canvas dimensions overflow usize");
        Self {
            width,
            height,
            buffer: vec![0; len],
        }
    }

    pub fn clear(&mut self, color: Color) {
        for chunk in self.buffer.chunks_exact_mut(4) {
            chunk[0] = color.r;
            chunk[1] = color.g;
            chunk[2] = color.b;
            chunk[3] = color.a;
        }
    }

    #[inline(always)]
    pub fn put_pixel(&mut self, x: i32, y: i32, color: Color) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let idx = ((y as usize) * self.width + (x as usize)) * 4;
        self.buffer[idx] = color.r;
        self.buffer[idx + 1] = color.g;
        self.buffer[idx + 2] = color.b;
        self.buffer[idx + 3] = color.a;
    }

    #[inline(always)]
    pub fn blend_pixel_alpha(&mut self, x: i32, y: i32, color: Color) {
        if color.a == 0 || x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let idx = ((y as usize) * self.width + (x as usize)) * 4;
        let sa = color.a as u32;
        let inv_sa = 255 - sa;

        let dr = self.buffer[idx] as u32;
        let dg = self.buffer[idx + 1] as u32;
        let db = self.buffer[idx + 2] as u32;

        self.buffer[idx] = ((color.r as u32 * sa + dr * inv_sa) / 255) as u8;
        self.buffer[idx + 1] = ((color.g as u32 * sa + dg * inv_sa) / 255) as u8;
        self.buffer[idx + 2] = ((color.b as u32 * sa + db * inv_sa) / 255) as u8;
        self.buffer[idx + 3] = 255;
    }

    #[inline(always)]
    pub fn blend_pixel_additive(&mut self, x: i32, y: i32, color: Color) {
        if color.a == 0 || x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let idx = ((y as usize) * self.width + (x as usize)) * 4;
        let sa = color.a as u32;

        let dr = self.buffer[idx] as u32;
        let dg = self.buffer[idx + 1] as u32;
        let db = self.buffer[idx + 2] as u32;

        let add_r = (color.r as u32 * sa) / 255;
        let add_g = (color.g as u32 * sa) / 255;
        let add_b = (color.b as u32 * sa) / 255;

        self.buffer[idx] = (dr + add_r).min(255) as u8;
        self.buffer[idx + 1] = (dg + add_g).min(255) as u8;
        self.buffer[idx + 2] = (db + add_b).min(255) as u8;
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: Color) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = x.saturating_add(w).min(self.width as i32);
        let y1 = y.saturating_add(h).min(self.height as i32);

        if color.a == 255 {
            for py in y0..y1 {
                let start_idx = ((py as usize) * self.width + (x0 as usize)) * 4;
                let end_idx = ((py as usize) * self.width + (x1 as usize)) * 4;
                for chunk in self.buffer[start_idx..end_idx].chunks_exact_mut(4) {
                    chunk[0] = color.r;
                    chunk[1] = color.g;
                    chunk[2] = color.b;
                    chunk[3] = 255;
                }
            }
        } else {
            for py in y0..y1 {
                for px in x0..x1 {
                    self.blend_pixel_alpha(px, py, color);
                }
            }
        }
    }

    pub fn blit_rgba(&mut self, dest_x: i32, dest_y: i32, src_w: usize, src_h: usize, src_data: &[u8]) {
        let required = match src_w.checked_mul(src_h).and_then(|p| p.checked_mul(4)) {
            Some(n) => n,
            None => return,
        };
        if src_data.len() < required {
            return;
        }
        let src_w_i32 = i32::try_from(src_w).unwrap_or(i32::MAX);
        let src_h_i32 = i32::try_from(src_h).unwrap_or(i32::MAX);
        let x0 = dest_x.max(0);
        let y0 = dest_y.max(0);
        let x1 = dest_x.saturating_add(src_w_i32).min(self.width as i32);
        let y1 = dest_y.saturating_add(src_h_i32).min(self.height as i32);

        if x0 >= x1 || y0 >= y1 {
            return;
        }

        for py in y0..y1 {
            let sy = (py - dest_y) as usize;
            let sx_start = (x0 - dest_x) as usize;
            let copy_len = (x1 - x0) as usize;

            let dest_idx = ((py as usize) * self.width + (x0 as usize)) * 4;
            let src_idx = (sy * src_w + sx_start) * 4;

            self.buffer[dest_idx..dest_idx + copy_len * 4]
                .copy_from_slice(&src_data[src_idx..src_idx + copy_len * 4]);
        }
    }

    pub fn fill_rect_additive(&mut self, x: i32, y: i32, w: i32, h: i32, color: Color) {
        if w <= 0 || h <= 0 || color.a == 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = x.saturating_add(w).min(self.width as i32);
        let y1 = y.saturating_add(h).min(self.height as i32);

        for py in y0..y1 {
            for px in x0..x1 {
                self.blend_pixel_additive(px, py, color);
            }
        }
    }

    pub fn fill_rect_vertical_gradient(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        top_color: Color,
        bot_color: Color,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        for i in 0..h {
            let t = if h > 1 { i as f32 / (h - 1) as f32 } else { 0.0 };
            let c = top_color.lerp(bot_color, t);
            self.fill_rect(x, y + i, w, 1, c);
        }
    }

    pub fn draw_rect_outline(&mut self, x: i32, y: i32, w: i32, h: i32, color: Color) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.fill_rect(x, y, w, 1, color);
        self.fill_rect(x, y + h - 1, w, 1, color);
        self.fill_rect(x, y, 1, h, color);
        self.fill_rect(x + w - 1, y, 1, h, color);
    }

    pub fn draw_circle_additive(
        &mut self,
        cx: i32,
        cy: i32,
        radius: i32,
        center_color: Color,
        edge_color: Color,
    ) {
        let r_f = radius as f32;
        if r_f <= 0.0 {
            return;
        }

        let x0 = cx.saturating_sub(radius).max(0);
        let y0 = cy.saturating_sub(radius).max(0);
        let x1 = cx.saturating_add(radius).min(self.width as i32);
        let y1 = cy.saturating_add(radius).min(self.height as i32);

        for py in y0..=y1 {
            let dy = (py - cy) as i64;
            for px in x0..=x1 {
                let dx = (px - cx) as i64;
                let dist = ((dx * dx + dy * dy) as f64).sqrt() as f32;
                if dist <= r_f {
                    let t = dist / r_f;
                    let c = center_color.lerp(edge_color, t);
                    self.blend_pixel_additive(px, py, c);
                }
            }
        }
    }
}
