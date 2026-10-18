// BMS Player - High Performance Rust Clean-Room Edition
// Fully compliant with specifications spec/00 through spec/14

use bms_player::audio::AudioEngine;
use bms_player::bms::encoding::decode_bms_bytes;
use bms_player::bms::parser::{parse_bms, NoteKind, ParsedBms};
use bms_player::bms::preprocessor::preprocess_bms;
use bms_player::input::{InputState, KeyLayout};
use bms_player::judge::{JudgeWindows, PlayEngine, PlayNote};
use bms_player::options::{LaneOption, LaneRemapper};
use bms_player::render::canvas::{CANVAS_HEIGHT, CANVAS_WIDTH};
use bms_player::render::VisualRenderer;
use bms_player::scroll::ScrollCalculator;
use bms_player::timing::{create_timeline, scale_timeline_speed, Timeline};
use pixels::{Pixels, SurfaceTexture};
use rand::thread_rng;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Event, KeyboardInput, MouseButton, VirtualKeyCode, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoop};
use winit::window::WindowBuilder;

enum AppScene {
    Standby,
    Playing(PlaySession),
}

#[allow(dead_code)]
struct PlaySession {
    chart_path: Option<PathBuf>,
    raw_bms_text: String,
    parsed: ParsedBms,
    timeline: Timeline,
    speed_scaled_timeline: Timeline,
    speed_step: i32, // -12..12
    engine: PlayEngine,
    audio: AudioEngine,
    scroll: ScrollCalculator,
    layout: KeyLayout,
    lane_option_1p: LaneOption,
    lane_option_2p: LaneOption,
    flip: bool,
    start_measure: usize,
    session_start_time: Instant,
    current_ms: f64,
    last_frame_time: Instant,
    last_bgm_row_idx: usize,
    pub bga_path: Option<PathBuf>,
    pub total_duration_ms: f64,
}

impl PlaySession {
    pub fn new(
        raw_text: String,
        ext: &str,
        chart_dir: Option<&Path>,
        start_measure: usize,
        speed_step: i32,
        opt_1p: LaneOption,
        opt_2p: LaneOption,
        flip: bool,
        legacy_ln: bool,
        autoplay: bool,
    ) -> Result<Self, &'static str> {
        let speed_step = speed_step.clamp(-12, 12);
        let mut rng = thread_rng();
        let preprocessed = preprocess_bms(&raw_text, &mut rng);
        let mut parsed = parse_bms(&preprocessed, ext, true)?;
        parsed.apply_compensations(chart_dir);
        let style = parsed.play_style;

        // Apply lane options
        let remapper = LaneRemapper::new(style, opt_1p, opt_2p, flip, &mut rng);
        let mut remapped_parsed = parsed.clone();
        for ev in &mut remapped_parsed.events {
            for obj in &mut ev.lane_objects {
                obj.lane = remapper.remap(obj.lane);
            }
        }

        let timeline = create_timeline(&remapped_parsed);
        let speed_scaled = scale_timeline_speed(&timeline, speed_step);

        // Convert timeline objects to PlayNotes
        let mut play_notes: Vec<PlayNote> = Vec::new();
        let mut note_id = 0;

        let mut ln_starts: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();

        for row in &speed_scaled.rows {
            for obj in &row.lane_objects {
                let curr_id = note_id;
                note_id += 1;

                let mut note = PlayNote {
                    id: curr_id,
                    lane: obj.lane,
                    kind: obj.kind,
                    time_ms: obj.time_ms,
                    wav_id: obj.wav_id.clone(),
                    judged: false,
                    paired_end_id: None,
                };

                if obj.kind == NoteKind::LongNoteStart {
                    ln_starts.insert(obj.lane, curr_id);
                } else if obj.kind == NoteKind::LongNoteEnd {
                    if let Some(start_id) = ln_starts.remove(&obj.lane) {
                        note.paired_end_id = Some(start_id);
                        if let Some(start_note) = play_notes.get_mut(start_id) {
                            start_note.paired_end_id = Some(curr_id);
                        }
                    }
                }

                play_notes.push(note);
            }
        }

        let windows = JudgeWindows::from_rank(parsed.header.rank);
        let engine = PlayEngine::new(
            play_notes,
            windows,
            parsed.header.total,
            start_measure,
            legacy_ln,
            autoplay,
        );

        let mut audio = AudioEngine::new();
        audio.playback_speed = 2.0f32.powf(speed_step as f32 / 12.0);
        if let Some(dir) = chart_dir {
            audio.load_samples(dir, &parsed.header.wav_table);
        }

        let layout = KeyLayout::default_for_style(style);

        let start_time_ms = if start_measure > 0 {
            speed_scaled
                .measure_starts
                .iter()
                .find(|m| m.measure == start_measure)
                .map(|m| m.time_ms)
                .unwrap_or(0.0)
        } else {
            0.0
        };

        // Determine BGA file path (spec/09 sections 3 & 5)
        let mut bga_file = None;
        if let Some(dir) = chart_dir {
            for ev in &parsed.events {
                if let Some(ref bga_id) = ev.bga_base {
                    if let Some(fname) = parsed.header.bmp_table.get(bga_id) {
                        let p = dir.join(fname);
                        if p.is_file() {
                            bga_file = Some(p);
                            break;
                        }
                    }
                }
            }

            if bga_file.is_none() {
                let candidates = [
                    "video.mp4", "bga.mp4", "movie.mp4", "bg.mp4", "video.webm", "thumbnail.png",
                    "thumbnail.jpg", "stagefile.png", "stagefile.bmp", "banner.png",
                ];
                for cand in &candidates {
                    let p = dir.join(cand);
                    if p.is_file() {
                        bga_file = Some(p);
                        break;
                    }
                }
            }
        }

        let playback_speed = 2.0f32.powf(speed_step as f32 / 12.0) as f64;
        let mut total_duration_ms = speed_scaled.total_length_ms;

        // Check BGA video duration (wait until video finishes)
        if let Some(ref p) = bga_file {
            let is_video = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|ext| {
                    let lower = ext.to_ascii_lowercase();
                    lower == "mp4" || lower == "webm" || lower == "avi" || lower == "wmv" || lower == "mpg" || lower == "mpeg"
                })
                .unwrap_or(false);
            if is_video {
                if let Some(dur) = bms_player::render::bga::query_media_duration_ms(p) {
                    let scaled = dur / playback_speed;
                    if scaled > total_duration_ms {
                        total_duration_ms = scaled;
                    }
                }
            }
        }

        // Check BGM audio files duration (wait until BGM finishes)
        if let Some(dir) = chart_dir {
            // 같은 음원 ID가 수천 번 반복되므로 ID당 한 번만 ffprobe를 호출한다
            let mut seen_bgm_ids = std::collections::HashSet::new();
            for ev in &parsed.events {
                for bgm_id in &ev.bgm_wavs {
                    if !seen_bgm_ids.insert(bgm_id) {
                        continue;
                    }
                    if let Some(fname) = parsed.header.wav_table.get(bgm_id) {
                        let exts = [".wav", ".ogg", ".flac", ".mp3"];
                        if let Some(p) = AudioEngine::find_sound_file(dir, fname, &exts) {
                            if let Some(dur) = bms_player::render::bga::query_media_duration_ms(&p) {
                                let scaled = dur / playback_speed;
                                if scaled > total_duration_ms {
                                    total_duration_ms = scaled;
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(Self {
            chart_path: chart_dir.map(|p| p.to_path_buf()),
            raw_bms_text: raw_text,
            parsed,
            timeline,
            speed_scaled_timeline: speed_scaled,
            speed_step,
            engine,
            audio,
            scroll: ScrollCalculator {
                high_speed: 2.5,
                ..Default::default()
            },
            layout,
            lane_option_1p: opt_1p,
            lane_option_2p: opt_2p,
            flip,
            start_measure,
            session_start_time: Instant::now(),
            current_ms: start_time_ms,
            last_frame_time: Instant::now(),
            last_bgm_row_idx: 0,
            bga_path: bga_file,
            total_duration_ms,
        })
    }

    /// 현재 재생 시각이 속한 마디 (spec/09 9절 "현재 마디")
    pub fn current_measure(&self) -> usize {
        self.speed_scaled_timeline
            .measure_starts
            .iter()
            .rev()
            .find(|m| m.time_ms <= self.current_ms)
            .map(|m| m.measure)
            .unwrap_or(0)
    }

    /// 차트의 마지막 마디 (경계 고정용)
    pub fn last_measure(&self) -> usize {
        self.speed_scaled_timeline.measure_starts.last().map(|m| m.measure).unwrap_or(0)
    }

    /// 음악 배속 단계를 바꾸고 현재 마디에서 재시작 (spec/09 8절)
    pub fn set_speed_step(&mut self, step: i32) {
        let measure = self.current_measure();
        self.speed_step = step.clamp(-12, 12);
        self.restart(measure);
    }

    pub fn restart(&mut self, target_measure: usize) {
        self.audio.stop_all();
        if let Ok(new_sess) = PlaySession::new(
            self.raw_bms_text.clone(),
            "bms",
            self.chart_path.as_deref(),
            target_measure,
            self.speed_step,
            self.lane_option_1p,
            self.lane_option_2p,
            self.flip,
            self.engine.judge.legacy_ln_mode,
            self.engine.autoplay,
        ) {
            *self = new_sess;
        }
    }
}

fn sync_session_bga(visual: &mut VisualRenderer, sess: &PlaySession) {
    visual.bga.stop();
    if let Some(ref path) = sess.bga_path {
        let is_video = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|ext| {
                let lower = ext.to_ascii_lowercase();
                lower == "mp4" || lower == "webm" || lower == "avi" || lower == "wmv" || lower == "mpg" || lower == "mpeg"
            })
            .unwrap_or(false);

        if is_video {
            visual.bga.load_video(path, sess.current_ms);
        } else {
            visual.bga.load_image(path);
        }
    }
}

fn create_sample_demo_bms() -> String {
    "\
#TITLE SUPERNOVA HYPERDRIVE (DEMO)
#ARTIST Clean-Room Engine
#GENRE HI-SPEED ARCADE
#BPM 145
#RANK 2
#TOTAL 360
#00011:01000100
#00012:00010001
#00013:01000100
#00014:00010001
#00015:01000100
#00016:01000000
#00018:00010001
#00019:01010101
#00111:01010101
#00112:01000100
#00113:00010001
#00114:01010101
#00115:00010001
#00116:01000100
#00118:01010101
#00119:00010001
#00251:01000100
#00252:00010001
#00253:01000100
#00216:01000000
#00218:01010101
#00219:01010101
#00311:0101010101010101
#00312:01010101
#00313:0101010101010101
#00314:01010101
#00315:0101010101010101
#00318:01010101
#00319:01010101
"
    .to_string()
}

fn open_bms_file_dialog() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use std::process::Command;
        let script = r#"[System.Reflection.Assembly]::LoadWithPartialName("System.Windows.Forms") | Out-Null
$f = New-Object System.Windows.Forms.OpenFileDialog
$f.Filter = "BMS Files (*.bms;*.bme;*.bml;*.pms)|*.bms;*.bme;*.bml;*.pms|All Files (*.*)|*.*"
$f.Title = "BMS 차트 파일 열기"
if ($f.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
    [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
    Write-Output $f.FileName
}"#;
        let output = Command::new("powershell")
            .args(&["-NoProfile", "-NonInteractive", "-Command", script])
            .output()
            .ok()?;
        if output.status.success() {
            let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !path_str.is_empty() {
                let p = PathBuf::from(path_str);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn load_bms_chart(
    path: &Path,
    start_measure: usize,
    speed_step: i32,
    opt_1p: LaneOption,
    opt_2p: LaneOption,
    flip: bool,
    legacy_ln: bool,
    autoplay: bool,
) -> Result<PlaySession, &'static str> {
    let bytes = fs::read(path).map_err(|_| "Failed to read BMS file")?;
    let decoded = decode_bms_bytes(&bytes).map_err(|_| "Failed to decode BMS file")?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bms");
    let parent = path.parent();
    PlaySession::new(
        decoded,
        ext,
        parent,
        start_measure,
        speed_step,
        opt_1p,
        opt_2p,
        flip,
        legacy_ln,
        autoplay,
    )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();

    let mut initial_bms_path: Option<PathBuf> = None;
    let mut start_measure = 0;
    let mut opt_1p = LaneOption::Off;
    let mut opt_2p = LaneOption::Off;
    let mut flip = false;
    let mut legacy_ln = true;
    let mut autoplay = true;

    let mut i = 1;
    while i < args.len() {
        let arg = &args[i];
        let upper = arg.to_ascii_uppercase();
        if upper == "-TESTPLAY" || upper == "/TESTPLAY" {
            autoplay = false;
        } else if upper == "-FLIP" || upper == "/FLIP" {
            flip = true;
        } else if (upper == "-S" || upper == "/S") && i + 1 < args.len() {
            i += 1;
            if let Ok(m) = args[i].parse::<usize>() {
                start_measure = m;
            }
        } else if (upper == "-L" || upper == "/L") && i + 1 < args.len() {
            i += 1;
            legacy_ln = args[i] == "1";
        } else if (upper == "-RANMIR" || upper == "/RANMIR") && i + 1 < args.len() {
            i += 1;
            let parts: Vec<&str> = args[i].split(',').collect();
            let parse_opt = |s: &str| match s.to_ascii_uppercase().as_str() {
                "RANDOM" => LaneOption::Random,
                "MIRROR" => LaneOption::Mirror,
                "ROTATE" => LaneOption::Rotate,
                "CROSS" => LaneOption::Cross,
                "XROTATE" => LaneOption::CrossRotate,
                "SPLIT" => LaneOption::Split,
                "ODDEVEN" => LaneOption::OddEven,
                "SPREAD" => LaneOption::Spread,
                _ => LaneOption::Off,
            };
            if !parts.is_empty() {
                opt_1p = parse_opt(parts[0]);
                opt_2p = if parts.len() > 1 {
                    parse_opt(parts[1])
                } else {
                    opt_1p
                };
            }
        } else if !arg.starts_with('-') && !arg.starts_with('/') {
            let p = PathBuf::from(arg);
            if p.is_file() {
                initial_bms_path = Some(p);
            }
        }
        i += 1;
    }

    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("BMS Player - Rust Clean-Room Edition")
        .with_inner_size(LogicalSize::new(CANVAS_WIDTH as f64, CANVAS_HEIGHT as f64))
        .with_min_inner_size(LogicalSize::new(640.0, 360.0))
        .build(&event_loop)?;

    let surface_texture = SurfaceTexture::new(CANVAS_WIDTH as u32, CANVAS_HEIGHT as u32, &window);
    let mut pixels = Pixels::new(CANVAS_WIDTH as u32, CANVAS_HEIGHT as u32, surface_texture)?;

    let mut visual = VisualRenderer::new();
    let mut input = InputState::new();

    let mut scene = if let Some(ref path) = initial_bms_path {
        match load_bms_chart(
            path,
            start_measure,
            0,
            opt_1p,
            opt_2p,
            flip,
            legacy_ln,
            autoplay,
        ) {
            Ok(sess) => {
                sync_session_bga(&mut visual, &sess);
                AppScene::Playing(sess)
            }
            Err(_) => AppScene::Standby,
        }
    } else {
        AppScene::Standby
    };

    let mut held_lanes = [false; 20];
    // 음악 배속 키 상태: [7 (−), 8 (+)] — 둘을 동시에 누르면 리셋
    let mut speed_keys_held = [false; 2];
    let mut auto_replay = true;
    let mut cursor_canvas_pos = (0.0f64, 0.0f64);
    let mut window_size = (CANVAS_WIDTH as f64, CANVAS_HEIGHT as f64);
    let _start_instant = Instant::now();

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Poll;

        match event {
            Event::RedrawRequested(_) => {
                let now = Instant::now();

                match &mut scene {
                    AppScene::Standby => {
                        visual.render_standby_screen();
                    }
                    AppScene::Playing(sess) => {
                        let dt_ms = (now - sess.last_frame_time).as_secs_f64() * 1000.0;
                        sess.last_frame_time = now;
                        sess.current_ms += dt_ms;

                        visual.update_animations(dt_ms as f32, held_lanes[0] || held_lanes[10], &held_lanes);

                        let sounds = sess.engine.update(sess.current_ms, dt_ms);
                        for snd in sounds {
                            sess.audio.play_keysound(&snd);
                        }

                        // Trigger hit explosions and auto keybeams
                        let judge_y = 548 - (sess.scroll.lift_pct * 4.0) as i32;
                        let play_x = 40;
                        let pillar_w = 12;
                        let scratch_w = 72;
                        let key_w = 44;
                        let active_lanes = sess.parsed.play_style.active_lanes();
                        let is_double = sess.parsed.play_style.is_double();
                        let center_pillar_w = if is_double { 24 } else { 0 };

                        let mut lane_x_positions = [0i32; 20];
                        let mut cur_x = play_x + pillar_w;
                        for &lane in &active_lanes {
                            if is_double && lane == 10 {
                                cur_x += center_pillar_w;
                            }
                            lane_x_positions[lane] = cur_x;
                            let lw = if lane == 0 || lane == 10 { scratch_w } else { key_w };
                            cur_x += lw;
                        }

                        for (lane, grade) in sess.engine.drain_hit_events() {
                            let lw = if lane == 0 || lane == 10 { scratch_w } else { key_w };
                            let cx = lane_x_positions[lane] + lw / 2;
                            let l_color = bms_player::render::procedural::ProceduralTextures::get_lane_color(sess.parsed.play_style, lane);
                            visual.trigger_hit_explosion(cx, judge_y, grade, l_color);
                            if sess.engine.autoplay {
                                visual.trigger_key_down(lane);
                            }
                        }

                        if let Some((grade, timing, _)) = sess.engine.judge.last_judge {
                            visual.trigger_judge_popup(grade, timing);
                        }

                        while sess.last_bgm_row_idx < sess.speed_scaled_timeline.rows.len() {
                            let row = &sess.speed_scaled_timeline.rows[sess.last_bgm_row_idx];
                            if row.time_ms <= sess.current_ms {
                                for bgm in &row.bgm_wavs {
                                    sess.audio.play_bgm(bgm);
                                }
                                sess.last_bgm_row_idx += 1;
                            } else {
                                break;
                            }
                        }

                        let mut curr_bpm = sess.parsed.header.base_bpm;
                        for row in &sess.speed_scaled_timeline.rows {
                            if row.time_ms <= sess.current_ms {
                                if let Some(b) = row.bpm_change {
                                    curr_bpm = b.abs();
                                }
                            } else {
                                break;
                            }
                        }

                        visual.render_frame(
                            sess.parsed.play_style,
                            &sess.speed_scaled_timeline,
                            &sess.engine.notes,
                            sess.current_ms,
                            &sess.scroll,
                            &sess.engine.judge,
                            &held_lanes,
                            &sess.parsed.header.title,
                            &sess.parsed.header.artist,
                            curr_bpm,
                            sess.engine.autoplay,
                            auto_replay,
                            sess.lane_option_1p,
                        );

                        // 자동 리플레이: 곡(노트, BGA 영상, BGM 음원) 종료 후 1.2초 뒤 자동으로 처음부터 다시 시작
                        let total_time = sess.total_duration_ms.max(sess.speed_scaled_timeline.total_length_ms);
                        let video_playing = visual.bga.is_video_playing();
                        let bgm_playing = sess.audio.is_bgm_playing();

                        if auto_replay
                            && !video_playing
                            && !bgm_playing
                            && total_time > 0.0
                            && sess.current_ms >= total_time + 1200.0
                        {
                            sess.restart(0);
                            sync_session_bga(&mut visual, sess);
                        }
                    }
                }

                let frame = pixels.frame_mut();
                frame.copy_from_slice(&visual.canvas.buffer);

                if let Err(err) = pixels.render() {
                    eprintln!("[Pixels] render error: {:?}", err);
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::MainEventsCleared => {
                window.request_redraw();
            }
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => {
                    *control_flow = ControlFlow::Exit;
                }
                WindowEvent::Resized(size) => {
                    window_size = (size.width as f64, size.height as f64);
                    if let Err(err) = pixels.resize_surface(size.width, size.height) {
                        eprintln!("[Pixels] resize_surface error: {:?}", err);
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    let scale_x = CANVAS_WIDTH as f64 / window_size.0.max(1.0);
                    let scale_y = CANVAS_HEIGHT as f64 / window_size.1.max(1.0);
                    cursor_canvas_pos = (position.x * scale_x, position.y * scale_y);
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    match &scene {
                        AppScene::Standby => {
                            if let Some(path) = open_bms_file_dialog() {
                                if let Ok(new_sess) = load_bms_chart(&path, 0, 0, opt_1p, opt_2p, flip, legacy_ln, autoplay) {
                                    sync_session_bga(&mut visual, &new_sess);
                                    scene = AppScene::Playing(new_sess);
                                }
                            }
                        }
                        AppScene::Playing(_) => {
                            // [📂 다른 BMS 차트 불러오기] 버튼 영역: x: 760..=1240, y: 530..=570
                            if cursor_canvas_pos.0 >= 760.0
                                && cursor_canvas_pos.0 <= 1240.0
                                && cursor_canvas_pos.1 >= 530.0
                                && cursor_canvas_pos.1 <= 570.0
                            {
                                if let Some(path) = open_bms_file_dialog() {
                                    if let Ok(new_sess) = load_bms_chart(&path, 0, 0, opt_1p, opt_2p, flip, legacy_ln, autoplay) {
                                        sync_session_bga(&mut visual, &new_sess);
                                        scene = AppScene::Playing(new_sess);
                                    }
                                }
                            }
                        }
                    }
                }
                WindowEvent::DroppedFile(path) => {
                    if let Ok(new_sess) = load_bms_chart(&path, 0, 0, opt_1p, opt_2p, flip, legacy_ln, autoplay) {
                        sync_session_bga(&mut visual, &new_sess);
                        scene = AppScene::Playing(new_sess);
                    }
                }
                WindowEvent::KeyboardInput {
                    input:
                        KeyboardInput {
                            virtual_keycode: Some(key),
                            state,
                            ..
                        },
                    ..
                } => {
                    let is_down = state == ElementState::Pressed;
                    input.on_key_event(key, is_down);

                    if is_down && key == VirtualKeyCode::F7 {
                        auto_replay = !auto_replay;
                    }

                    let speed_key = match key {
                        VirtualKeyCode::Key7 => Some(0),
                        VirtualKeyCode::Key8 => Some(1),
                        _ => None,
                    };
                    if let Some(idx) = speed_key {
                        speed_keys_held[idx] = is_down;
                    }

                    match &mut scene {
                        AppScene::Standby => {
                            if is_down && (key == VirtualKeyCode::Space || key == VirtualKeyCode::D) {
                                let demo_bms = create_sample_demo_bms();
                                if let Ok(sess) = PlaySession::new(
                                    demo_bms,
                                    "bms",
                                    None,
                                    0,
                                    0,
                                    opt_1p,
                                    opt_2p,
                                    flip,
                                    legacy_ln,
                                    autoplay,
                                ) {
                                    sync_session_bga(&mut visual, &sess);
                                    scene = AppScene::Playing(sess);
                                }
                            }
                        }
                        AppScene::Playing(sess) => {
                            if let (Some(idx), true) = (speed_key, is_down) {
                                let step = if speed_keys_held[0] && speed_keys_held[1] {
                                    0
                                } else if idx == 0 {
                                    sess.speed_step - 1
                                } else {
                                    sess.speed_step + 1
                                };
                                sess.set_speed_step(step);
                                sync_session_bga(&mut visual, sess);
                            }

                            if let Some(lane) = sess.layout.get_lane_for_key(key) {
                                held_lanes[lane] = is_down;
                                if is_down {
                                    visual.trigger_key_down(lane);
                                    if let Some(wav) = sess.engine.on_key_down(lane, sess.current_ms) {
                                        sess.audio.play_keysound(&wav);
                                    }
                                } else {
                                    sess.engine.on_key_up(lane, sess.current_ms);
                                }
                            }

                            if is_down {
                                match key {
                                    VirtualKeyCode::F10 => {
                                        sess.engine.autoplay = !sess.engine.autoplay;
                                        sess.restart(0);
                                        sync_session_bga(&mut visual, sess);
                                    }
                                    VirtualKeyCode::Space => {
                                        sess.restart(0);
                                        sync_session_bga(&mut visual, sess);
                                    }
                                    VirtualKeyCode::F9 => {
                                        sess.lane_option_1p = if sess.lane_option_1p == LaneOption::Random {
                                            LaneOption::Off
                                        } else {
                                            LaneOption::Random
                                        };
                                        sess.restart(0);
                                        sync_session_bga(&mut visual, sess);
                                    }
                                    VirtualKeyCode::F8 => {
                                        sess.lane_option_1p = if sess.lane_option_1p == LaneOption::Mirror {
                                            LaneOption::Off
                                        } else {
                                            LaneOption::Mirror
                                        };
                                        sess.restart(0);
                                        sync_session_bga(&mut visual, sess);
                                    }
                                    VirtualKeyCode::Back => {
                                        sess.lane_option_1p = LaneOption::Off;
                                        sess.lane_option_2p = LaneOption::Off;
                                        sess.flip = false;
                                        sess.restart(0);
                                        sync_session_bga(&mut visual, sess);
                                    }
                                    VirtualKeyCode::F5 => {
                                        sess.restart(0);
                                        sync_session_bga(&mut visual, sess);
                                    }
                                    VirtualKeyCode::Key1 | VirtualKeyCode::F3 | VirtualKeyCode::LBracket => {
                                        sess.scroll.high_speed = (sess.scroll.high_speed - 0.25).max(0.25);
                                    }
                                    VirtualKeyCode::Key2 | VirtualKeyCode::F4 | VirtualKeyCode::RBracket => {
                                        sess.scroll.high_speed = (sess.scroll.high_speed + 0.25).min(10.0);
                                    }
                                    VirtualKeyCode::Key5 => {
                                        sess.scroll.lock_mode = sess.scroll.lock_mode.prev();
                                    }
                                    VirtualKeyCode::Key6 => {
                                        sess.scroll.lock_mode = sess.scroll.lock_mode.next();
                                    }
                                    VirtualKeyCode::Up => {
                                        let step = if input.is_held(VirtualKeyCode::LShift) || input.is_held(VirtualKeyCode::RShift) { 4 } else { 1 };
                                        let next_m = (sess.current_measure() + step).min(sess.last_measure());
                                        sess.restart(next_m);
                                        sync_session_bga(&mut visual, sess);
                                    }
                                    VirtualKeyCode::Down => {
                                        let step = if input.is_held(VirtualKeyCode::LShift) || input.is_held(VirtualKeyCode::RShift) { 4 } else { 1 };
                                        let prev_m = sess.current_measure().saturating_sub(step);
                                        sess.restart(prev_m);
                                        sync_session_bga(&mut visual, sess);
                                    }
                                    VirtualKeyCode::PageUp => {
                                        let next_m = (sess.current_measure() + 4).min(sess.last_measure());
                                        sess.restart(next_m);
                                        sync_session_bga(&mut visual, sess);
                                    }
                                    VirtualKeyCode::PageDown => {
                                        let prev_m = sess.current_measure().saturating_sub(4);
                                        sess.restart(prev_m);
                                        sync_session_bga(&mut visual, sess);
                                    }
                                    VirtualKeyCode::Key3 => {
                                        sess.audio.master_vol = (sess.audio.master_vol - 0.05).max(0.0);
                                    }
                                    VirtualKeyCode::Key4 => {
                                        sess.audio.master_vol = (sess.audio.master_vol + 0.05).min(1.0);
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
    });
}
