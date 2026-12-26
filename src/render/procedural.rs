// Procedural asset textures and baking

use crate::bms::style::PlayStyle;
use crate::judge::JudgeGrade;
use crate::render::canvas::{Canvas, Color};

pub struct ProceduralTextures {
    // Note textures: baked for different lane widths and colors
    // (width, height, Color, RGBA buffer)
}

impl ProceduralTextures {
    pub fn new() -> Self {
        Self {}
    }

    /// Lane color scheme
    pub fn get_lane_color(style: PlayStyle, lane: usize) -> Color {
        // Colors:
        let white = Color::from_hex(0xF2F0FA);
        let blue = Color::from_hex(0x6FA8FF);
        let yellow = Color::from_hex(0xFFD35C);
        let green = Color::from_hex(0x7EE08F);
        let red = Color::from_hex(0xFF5C6E);

        match style {
            PlayStyle::Style5Key => match lane {
                0 => red,     // Scratch
                1 | 3 | 5 => white,
                2 | 4 => blue,
                _ => white,
            },
            PlayStyle::Style7Key => match lane {
                0 => red,     // Scratch
                1 | 3 | 5 | 7 => white,
                2 | 4 | 6 => blue,
                _ => white,
            },
            PlayStyle::Style9ButtonStandard | PlayStyle::Style9ButtonBme => match lane {
                1 | 9 => white,
                2 | 8 => yellow,
                3 | 7 => green,
                4 | 6 => blue,
                5 => red,
                _ => white,
            },
            PlayStyle::Style10Key | PlayStyle::Style14Key => {
                let base_lane = if lane >= 10 { lane - 10 } else { lane };
                if base_lane == 0 {
                    red
                } else if base_lane % 2 == 1 {
                    white
                } else {
                    blue
                }
            }
        }
    }

    /// Renders a procedurally generated note at (x, y) with width `w` and height 14
    pub fn draw_note(canvas: &mut Canvas, x: i32, y: i32, w: i32, base_color: Color) {
        if w <= 0 {
            return;
        }
        let h = 14;
        for j in 0..h {
            let t = j as f32 / (h - 1) as f32;
            let s = 0.72 + 0.38 * (std::f32::consts::PI * t).sin();

            for i in 0..w {
                // Rounded corner check (radius 2)
                let is_corner = (i < 2 || i >= w - 2) && (j < 2 || j >= h - 2);
                if is_corner && ((i == 0 || i == w - 1) && (j == 0 || j == h - 1)) {
                    continue; // Skip extreme corner pixel
                }

                let mut r = (base_color.r as f32 * s).clamp(0.0, 255.0);
                let mut g = (base_color.g as f32 * s).clamp(0.0, 255.0);
                let mut b = (base_color.b as f32 * s).clamp(0.0, 255.0);

                // Top 1px highlight: 45% white blend
                if j == 0 {
                    r = r * 0.55 + 255.0 * 0.45;
                    g = g * 0.55 + 255.0 * 0.45;
                    b = b * 0.55 + 255.0 * 0.45;
                }
                // Bottom 1px shadow: 40% black blend
                if j == h - 1 {
                    r *= 0.60;
                    g *= 0.60;
                    b *= 0.60;
                }
                // Left and right 1px edges: 70% color
                if i == 0 || i == w - 1 {
                    r *= 0.70;
                    g *= 0.70;
                    b *= 0.70;
                }
                // Horizontal shine: center 40% has 8% white overlay
                let x_frac = i as f32 / w as f32;
                if x_frac >= 0.30 && x_frac <= 0.70 {
                    r = r * 0.92 + 255.0 * 0.08;
                    g = g * 0.92 + 255.0 * 0.08;
                    b = b * 0.92 + 255.0 * 0.08;
                }

                canvas.blend_pixel_alpha(
                    x + i,
                    y + j,
                    Color::rgba(r as u8, g as u8, b as u8, base_color.a),
                );
            }
        }
    }

    /// Renders a procedurally generated long note body
    pub fn draw_ln_body(
        canvas: &mut Canvas,
        x: i32,
        y0: i32,
        y1: i32,
        w: i32,
        base_color: Color,
        is_holding: bool,
    ) {
        if y1 <= y0 {
            return;
        }

        let body_w = (w - 8).max(4);
        let offset_x = x + 4;

        let alpha = if is_holding { 220 } else { 190 };
        let hold_boost = if is_holding { 1.25 } else { 1.0 };

        // Precompute horizontal sine profile once instead of per vertical pixel
        let denom = (body_w - 1).max(1) as f32;
        let mut stack_prof = [0.0f32; 128];
        let heap_prof: Vec<f32>;
        let profs: &[f32] = if body_w as usize <= stack_prof.len() {
            for px in 0..body_w as usize {
                let x_norm = px as f32 / denom;
                stack_prof[px] = 0.55 + 0.35 * (std::f32::consts::PI * x_norm).sin();
            }
            &stack_prof[..body_w as usize]
        } else {
            heap_prof = (0..body_w)
                .map(|px| 0.55 + 0.35 * (std::f32::consts::PI * (px as f32 / denom)).sin())
                .collect();
            &heap_prof
        };

        for py in y0..y1 {
            // Flowing horizontal stripes every 8px (alpha 10%)
            let is_stripe = (py % 8) < 2;

            for (px, &prof) in profs.iter().enumerate() {
                let mut r = (base_color.r as f32 * prof * hold_boost).min(255.0);
                let mut g = (base_color.g as f32 * prof * hold_boost).min(255.0);
                let mut b = (base_color.b as f32 * prof * hold_boost).min(255.0);

                if is_holding {
                    r = r * 0.92 + 255.0 * 0.08;
                    g = g * 0.92 + 255.0 * 0.08;
                    b = b * 0.92 + 255.0 * 0.08;
                }

                if is_stripe {
                    r = (r * 1.1).min(255.0);
                    g = (g * 1.1).min(255.0);
                    b = (b * 1.1).min(255.0);
                }

                canvas.blend_pixel_alpha(
                    offset_x + px as i32,
                    py,
                    Color::rgba(r as u8, g as u8, b as u8, alpha),
                );
            }
        }
    }

    /// Renders arcade-grade laser keybeam spanning the full lane
    pub fn draw_keybeam(
        canvas: &mut Canvas,
        x: i32,
        judge_y: i32,
        play_y: i32,
        w: i32,
        color: Color,
        progress: f32, // 1.0 = full down, 0.0 = completely faded
    ) {
        if !progress.is_finite() || progress <= 0.01 || w <= 0 {
            return;
        }
        let progress = progress.clamp(0.0, 1.0);

        let total_h = (judge_y - play_y).max(1);

        // 1. Bottom flare on judgement line
        let flare_alpha = (200.0 * progress) as u8;
        canvas.fill_rect_additive(
            x - 3,
            judge_y - 6,
            w + 6,
            12,
            Color::rgba(255, 255, 255, flare_alpha / 2),
        );
        canvas.fill_rect_additive(
            x,
            judge_y - 4,
            w,
            8,
            Color::rgba(color.r, color.g, color.b, flare_alpha),
        );

        // 2. Full-height laser beam column
        let core_w = (w as f32 * 0.40).max(4.0) as i32;
        let core_x = x + (w - core_w) / 2;

        let glow_color = Color::rgb(
            (color.r as f32 * 0.75 + 255.0 * 0.25) as u8,
            (color.g as f32 * 0.75 + 255.0 * 0.25) as u8,
            (color.b as f32 * 0.75 + 255.0 * 0.25) as u8,
        );
        let core_color = Color::rgb(
            (color.r as f32 * 0.20 + 255.0 * 0.80) as u8,
            (color.g as f32 * 0.20 + 255.0 * 0.80) as u8,
            (color.b as f32 * 0.20 + 255.0 * 0.80) as u8,
        );

        for j in 0..total_h {
            let y = judge_y - j;
            if y < play_y {
                break;
            }

            let v_factor = (1.0 - (j as f32 / total_h as f32)).powf(1.15);
            let glow_a = (140.0 * v_factor * progress) as u8;
            let core_a = (175.0 * v_factor * progress) as u8;

            if glow_a > 0 {
                // Wide lane glow
                canvas.fill_rect_additive(x + 1, y, w - 2, 1, glow_color.with_alpha(glow_a));
            }
            if core_a > 0 {
                // Bright neon center core
                canvas.fill_rect_additive(core_x, y, core_w, 1, core_color.with_alpha(core_a));
            }
        }
    }

    /// Renders dazzling hit explosion with core flash, 8-way cross rays, shockwave rings, and flying sparks
    pub fn draw_hit_explosion(
        canvas: &mut Canvas,
        cx: i32,
        cy: i32,
        grade: JudgeGrade,
        lane_color: Color,
        age_ms: f32, // 0..280 ms
    ) {
        if !age_ms.is_finite() || age_ms < 0.0 || age_ms >= 280.0 {
            return;
        }

        let progress = age_ms / 280.0;
        let fade = (1.0 - progress).max(0.0);

        let (core_c, main_c, spark_c) = match grade {
            JudgeGrade::PGreat => (
                Color::from_hex(0xFFFFF0),
                Color::from_hex(0xFFD700),
                Color::from_hex(0xFFB800),
            ),
            JudgeGrade::Great => (
                Color::from_hex(0xFFF0D0),
                Color::from_hex(0xFFA024),
                Color::from_hex(0xFF8000),
            ),
            JudgeGrade::Good => (
                Color::from_hex(0xEAFFE8),
                Color::from_hex(0x52E070),
                Color::from_hex(0x32C854),
            ),
            JudgeGrade::Bad | JudgeGrade::Poor | JudgeGrade::EmptyPoor => (
                Color::from_hex(0xFFE0E0),
                Color::from_hex(0xC05080),
                Color::from_hex(0x903060),
            ),
        };

        // 1. Center intense flash (0..110 ms)
        if age_ms < 110.0 {
            let flash_prog = age_ms / 110.0;
            let flash_alpha = (240.0 * (1.0 - flash_prog)) as u8;
            let flash_r = (14.0 * (1.0 + flash_prog * 0.4)) as i32;
            canvas.draw_circle_additive(
                cx,
                cy,
                flash_r,
                Color::rgba(255, 255, 255, flash_alpha),
                core_c.with_alpha(0),
            );
        }

        // 2. 8-direction Star & Cross Flare (0..190 ms)
        if age_ms < 190.0 {
            let flare_prog = age_ms / 190.0;
            let flare_fade = (1.0 - flare_prog).powf(1.5);
            let flare_alpha = (230.0 * flare_fade) as u8;

            let h_len = (70.0 * (1.0 - flare_prog * 0.2)) as i32;
            let v_len = (45.0 * (1.0 - flare_prog * 0.2)) as i32;
            let d_len = (35.0 * (1.0 - flare_prog * 0.2)) as i32;

            // Horizontal ray
            canvas.fill_rect_additive(
                cx - h_len,
                cy - 1,
                h_len * 2,
                3,
                Color::rgba(core_c.r, core_c.g, core_c.b, flare_alpha),
            );
            // Vertical ray
            canvas.fill_rect_additive(
                cx - 1,
                cy - v_len,
                3,
                v_len * 2,
                Color::rgba(core_c.r, core_c.g, core_c.b, flare_alpha),
            );

            // Diagonal rays (45 deg)
            for d in -d_len..=d_len {
                if d != 0 {
                    let d_alpha = (flare_alpha as f32 * (1.0 - (d.abs() as f32 / d_len as f32))) as u8;
                    canvas.blend_pixel_additive(cx + d, cy + d, Color::rgba(main_c.r, main_c.g, main_c.b, d_alpha));
                    canvas.blend_pixel_additive(cx + d, cy - d, Color::rgba(main_c.r, main_c.g, main_c.b, d_alpha));
                }
            }
        }

        // 3. Double Expanding Shockwave Rings (0..280 ms)
        // Inner sharp white ring
        let inner_r = (8.0 + 38.0 * progress.powf(0.85)) as i32;
        let inner_alpha = (180.0 * fade) as u8;
        canvas.draw_circle_additive(
            cx,
            cy,
            inner_r,
            Color::rgba(255, 255, 255, inner_alpha),
            Color::rgba(255, 255, 255, 0),
        );

        // Outer vibrant colored ring
        let outer_r = (14.0 + 56.0 * progress.powf(0.75)) as i32;
        let outer_alpha = (160.0 * fade) as u8;
        canvas.draw_circle_additive(
            cx,
            cy,
            outer_r,
            Color::rgba(main_c.r, main_c.g, main_c.b, outer_alpha),
            Color::rgba(lane_color.r, lane_color.g, lane_color.b, 0),
        );

        // 4. Flying Sparks / Shards (12 directions)
        const SPARK_ANGLES: [f32; 12] = [
            0.0, 0.523, 1.047, 1.570, 2.094, 2.617,
            std::f32::consts::PI, 3.665, 4.188, 4.712, 5.235, 5.759,
        ];
        let spark_dist = 22.0 + 64.0 * progress.powf(0.8);
        let spark_alpha = (210.0 * fade.powf(1.2)) as u8;
        if spark_alpha > 0 {
            for (idx, &angle) in SPARK_ANGLES.iter().enumerate() {
                let speed_mult = if idx % 2 == 0 { 1.0 } else { 0.72 };
                let d = spark_dist * speed_mult;
                let sx = cx + (angle.cos() * d) as i32;
                let sy = cy + (angle.sin() * d * 0.7) as i32; // slightly elliptical

                canvas.fill_rect_additive(
                    sx - 1,
                    sy - 1,
                    2,
                    2,
                    Color::rgba(spark_c.r, spark_c.g, spark_c.b, spark_alpha),
                );
            }
        }
    }

    /// Draws metallic side frame pillar
    pub fn draw_pillar(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32) {
        let top_c = Color::from_hex(0x4B4666);
        let bot_c = Color::from_hex(0x1C1932);
        canvas.fill_rect_vertical_gradient(x, y, w, h, top_c, bot_c);

        // 1px left highlight #8A84AD
        canvas.fill_rect(x, y, 1, h, Color::from_hex(0x8A84AD));
        // 1px right shadow #07060F
        canvas.fill_rect(x + w - 1, y, 1, h, Color::from_hex(0x07060F));
    }

    /// Draws 3D keycaps and scratch turntable
    pub fn draw_keycap(
        canvas: &mut Canvas,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        is_pressed: bool,
        lane_color: Color,
        is_scratch: bool,
    ) {
        let draw_y = if is_pressed { y + 3 } else { y };

        if is_scratch {
            // Scratch turntable disk (diameter 64)
            let cx = x + w / 2;
            let cy = draw_y + h / 2;
            let radius = 28;

            canvas.draw_circle_additive(
                cx,
                cy,
                radius,
                Color::from_hex(0x2A2540),
                Color::from_hex(0x0F0D1C),
            );

            // Concentric grooves
            for r in [12, 18, 24] {
                canvas.draw_circle_additive(
                    cx,
                    cy,
                    r,
                    Color::rgba(140, 130, 180, 40),
                    Color::rgba(20, 15, 30, 0),
                );
            }

            // Center magenta label circle
            canvas.draw_circle_additive(
                cx,
                cy,
                8,
                Color::from_hex(0xE2487D),
                Color::from_hex(0x801040),
            );
            return;
        }

        // Standard keycap
        let top_c = if is_pressed {
            Color::from_hex(0x605A85)
        } else {
            Color::from_hex(0x282342)
        };
        let bot_c = if is_pressed {
            Color::from_hex(0x403A60)
        } else {
            Color::from_hex(0x141122)
        };

        canvas.fill_rect_vertical_gradient(x + 2, draw_y, w - 4, h, top_c, bot_c);

        // Highlight top 1px
        canvas.fill_rect(x + 2, draw_y, w - 4, 1, Color::from_hex(0x8A84AD));
        // Shadow bottom 2px
        canvas.fill_rect(x + 2, draw_y + h - 2, w - 4, 2, Color::from_hex(0x07060F));

        // When pressed: 60% lane color additive illumination
        if is_pressed {
            canvas.fill_rect_additive(
                x + 2,
                draw_y,
                w - 4,
                h,
                Color::rgba(lane_color.r, lane_color.g, lane_color.b, 150),
            );
        }
    }

    /// Renders 50-step segmented arcade life gauge
    pub fn draw_gauge(canvas: &mut Canvas, x: i32, y: i32, w: i32, gauge_val: f64) {
        if w <= 0 {
            return;
        }
        let gauge_val = if gauge_val.is_finite() {
            gauge_val.clamp(0.0, 100.0)
        } else {
            0.0
        };
        let total_blocks = 50;
        let clear_block = 40; // 80% mark

        let block_w = ((w as f32 / total_blocks as f32) - 2.0).max(0.0);
        let block_h = 14;

        // Current blocks filled
        let active_blocks = ((gauge_val / 100.0) * total_blocks as f64).floor() as usize;

        for i in 0..total_blocks {
            let bx = x + (i as f32 * (block_w + 2.0)) as i32;

            if i < active_blocks {
                let (top_c, bot_c) = if i < clear_block {
                    // Pre-clear: Teal gradient #46C2B0 -> #7FE8C8
                    (Color::from_hex(0x7FE8C8), Color::from_hex(0x46C2B0))
                } else {
                    // Post-clear: Amber gradient #FFE08A -> #FFB347
                    (Color::from_hex(0xFFE08A), Color::from_hex(0xFFB347))
                };
                canvas.fill_rect_vertical_gradient(bx, y, block_w as i32, block_h, top_c, bot_c);
            } else {
                // Empty block: #1B1730, or danger #3A1426 before 80%
                let empty_c = if i < clear_block {
                    Color::from_hex(0x3A1426)
                } else {
                    Color::from_hex(0x1B1730)
                };
                canvas.fill_rect(bx, y, block_w as i32, block_h, empty_c);
            }

            // 1px clear line indicator at block 40
            if i == clear_block {
                canvas.fill_rect(bx - 1, y - 2, 2, block_h + 4, Color::from_hex(0xFFFFFF));
            }
        }
    }
}
