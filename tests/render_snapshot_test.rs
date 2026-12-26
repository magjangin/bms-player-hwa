use bms_player::render::VisualRenderer;
use bms_player::render::canvas::{CANVAS_WIDTH, CANVAS_HEIGHT, Color};
use bms_player::bms::style::PlayStyle;
use bms_player::scroll::ScrollCalculator;
use bms_player::judge::{JudgeState, JudgeWindows, JudgeGrade, TimingIndicator};
use std::path::{Path, PathBuf};

fn snapshot_path(file_name: &str) -> PathBuf {
    let dir = std::env::var_os("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("bms_player_snapshots"));
    std::fs::create_dir_all(&dir).expect("Failed to create snapshot directory");
    dir.join(file_name)
}

#[test]
fn generate_standby_screen_snapshot() {
    let mut visual = VisualRenderer::new();
    visual.render_standby_screen();

    let output_path = snapshot_path("standby_snapshot.png");
    image::save_buffer(
        &output_path,
        &visual.canvas.buffer,
        CANVAS_WIDTH as u32,
        CANVAS_HEIGHT as u32,
        image::ExtendedColorType::Rgba8,
    ).expect("Failed to save standby snapshot");
}

#[test]
fn generate_playing_screen_snapshot() {
    let mut visual = VisualRenderer::new();
    let parsed = bms_player::bms::parser::parse_bms("#BPM 145\n#TOTAL 300\n#00111:01", "bms", true).unwrap();
    let timeline = bms_player::timing::create_timeline(&parsed);
    let notes = Vec::new();
    let scroll = ScrollCalculator {
        high_speed: 2.5,
        ..Default::default()
    };
    let mut judge = JudgeState::new(JudgeWindows::from_rank(2), 300.0, 500, 0, true);
    judge.combo = 142;
    judge.ex_score = 284;

    // Trigger keybeam on lane 1, 3, 5
    visual.trigger_key_down(1);
    visual.trigger_key_down(3);
    visual.trigger_key_down(5);

    // Trigger dazzling hit explosion on lane 3 (judge_y = 548)
    // lane 3 x: 40 + 12 + 72 + 44 + 44 + 22 = 234
    visual.trigger_hit_explosion(234, 548, JudgeGrade::PGreat, Color::from_hex(0x6FA8FF));
    visual.trigger_judge_popup(JudgeGrade::PGreat, TimingIndicator::Fast);

    let mut held_lanes = [false; 20];
    held_lanes[1] = true;
    held_lanes[3] = true;

    visual.render_frame(
        PlayStyle::Style7Key,
        &timeline,
        &notes,
        15000.0,
        &scroll,
        &judge,
        &held_lanes,
        "SUPERNOVA HYPERDRIVE",
        "Engine",
        145.0,
    );

    let output_path = snapshot_path("playing_snapshot.png");
    image::save_buffer(
        &output_path,
        &visual.canvas.buffer,
        CANVAS_WIDTH as u32,
        CANVAS_HEIGHT as u32,
        image::ExtendedColorType::Rgba8,
    ).expect("Failed to save playing snapshot");
}

#[test]
fn test_14key_chart_renders_only_1p_snapshot() {
    let mut visual = VisualRenderer::new();
    let bms_text = "\
#TITLE 14KEY AS 1P TEST
#ARTIST Engine
#BPM 150
#TOTAL 300
#00021:10
#00111:01
#00118:01
#00128:01
";
    let parsed = bms_player::bms::parser::parse_bms(bms_text, "bms", true).unwrap();
    assert_eq!(parsed.play_style, PlayStyle::Style7Key);
    let timeline = bms_player::timing::create_timeline(&parsed);
    let notes = Vec::new();
    let scroll = ScrollCalculator {
        high_speed: 2.0,
        ..Default::default()
    };
    let judge = JudgeState::new(JudgeWindows::from_rank(2), 300.0, 500, 0, true);
    let held_lanes = [false; 20];

    visual.render_frame(
        parsed.play_style,
        &timeline,
        &notes,
        5000.0,
        &scroll,
        &judge,
        &held_lanes,
        &parsed.header.title,
        &parsed.header.artist,
        150.0,
    );

    // Visual geometry assertion:
    // Play area right boundary must not exceed x=444
    // Space between play area and info panel (x=445..471) must be background (#0A0814)
    let buffer = &visual.canvas.buffer;
    for y in 100..500 {
        for x in 446..470 {
            let idx = (y * CANVAS_WIDTH + x) * 4;
            let r = buffer[idx];
            let g = buffer[idx + 1];
            let b = buffer[idx + 2];
            // Background is #0A0814 (10, 8, 20)
            assert_eq!((r, g, b), (10, 8, 20), "Pixel at ({}, {}) in gap should be background, got ({},{},{})", x, y, r, g, b);
        }
    }

    let output_path = snapshot_path("playing_14key_as_1p_snapshot.png");
    image::save_buffer(
        &output_path,
        buffer,
        CANVAS_WIDTH as u32,
        CANVAS_HEIGHT as u32,
        image::ExtendedColorType::Rgba8,
    ).expect("Failed to save 14key as 1p snapshot");
}

#[test]
fn test_bga_playback_state() {
    let mut bga = bms_player::render::bga::BgaPlayer::new();
    assert!(!bga.is_video_playing());
    bga.update();
    assert!(!bga.is_video_playing());
    bga.stop();
    assert!(!bga.is_video_playing());

    // Nonexistent file returns None
    assert_eq!(bms_player::render::bga::query_media_duration_ms(Path::new("nonexistent.mp4")), None);
}


