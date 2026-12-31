// BMS Player - High Performance Rust Edition
// 오토플레이 전용 뷰어: 차트를 불러와 자동 연주하며 하이스피드(노트 간격)만 조절한다.

use bms_player::audio::AudioEngine;
use bms_player::bms::encoding::decode_bms_bytes;
use bms_player::bms::is_safe_relative_asset_path;
use bms_player::bms::parser::{parse_bms, NoteKind, ParsedBms};
use bms_player::bms::preprocessor::preprocess_bms;
use bms_player::judge::{JudgeWindows, PlayEngine, PlayNote};
use bms_player::render::bga::apply_no_window;
use bms_player::render::canvas::{CANVAS_HEIGHT, CANVAS_WIDTH};
use bms_player::render::VisualRenderer;
use bms_player::scroll::ScrollCalculator;
use bms_player::timing::{create_timeline, Timeline};
use pixels::{Pixels, SurfaceTexture};
use rand::thread_rng;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Event, KeyboardInput, MouseButton, VirtualKeyCode, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoop};
use winit::window::WindowBuilder;

enum AppScene {
    Standby,
    Playing(PlaySession),
}

struct PlaySession {
    // 처음부터 다시 시작(자동 리플레이)할 때 같은 차트를 다시 만들기 위한 원본
    raw_text: String,
    ext: String,
    chart_dir: Option<PathBuf>,
    parsed: ParsedBms,
    timeline: Timeline,
    engine: PlayEngine,
    audio: AudioEngine,
    scroll: ScrollCalculator,
    current_ms: f64,
    last_frame_time: Instant,
    last_bgm_row_idx: usize,
    last_bpm_row_idx: usize,
    current_bpm: f64,
    bga_path: Option<PathBuf>,
    /// 노트, BGA 영상, BGM 음원 중 가장 늦게 끝나는 시각 (자동 리플레이 기준)
    total_duration_ms: f64,
    /// 자동 리플레이 시 ffprobe/ffmpeg 재실행을 피하기 위한 경로별 길이 캐시
    media_durations: std::collections::HashMap<PathBuf, Option<f64>>,
}

impl PlaySession {
    fn new(raw_text: String, ext: &str, chart_dir: Option<&Path>) -> Result<Self, &'static str> {
        let mut audio = AudioEngine::new();
        let mut media_durations = std::collections::HashMap::new();
        let (parsed, timeline, engine, bga_path, total_duration_ms) =
            Self::prepare_chart(&raw_text, ext, chart_dir, &mut audio, &mut media_durations, false)?;
        let initial_bpm = parsed.header.base_bpm.abs();
        Ok(Self {
            raw_text,
            ext: ext.to_string(),
            chart_dir: chart_dir.map(|p| p.to_path_buf()),
            parsed,
            timeline,
            engine,
            audio,
            scroll: ScrollCalculator {
                high_speed: 2.5,
                ..Default::default()
            },
            current_ms: 0.0,
            last_frame_time: Instant::now(),
            last_bgm_row_idx: 0,
            last_bpm_row_idx: 0,
            current_bpm: initial_bpm,
            bga_path,
            total_duration_ms,
            media_durations,
        })
    }

    fn prepare_chart(
        raw_text: &str,
        ext: &str,
        chart_dir: Option<&Path>,
        audio: &mut AudioEngine,
        media_durations: &mut std::collections::HashMap<PathBuf, Option<f64>>,
        reuse_audio: bool,
    ) -> Result<(ParsedBms, Timeline, PlayEngine, Option<PathBuf>, f64), &'static str> {
        let mut rng = thread_rng();
        let preprocessed = preprocess_bms(raw_text, &mut rng);
        let mut parsed = parse_bms(&preprocessed, ext, true)?;
        parsed.apply_compensations(chart_dir);

        let timeline = create_timeline(&parsed);

        // Convert timeline objects to PlayNotes
        let mut play_notes: Vec<PlayNote> = Vec::new();
        let mut note_id = 0;

        let mut ln_starts: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();

        for row in &timeline.rows {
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
        // 시작 마디 0, 레거시 롱노트, 오토플레이 고정
        let engine = PlayEngine::new(play_notes, windows, parsed.header.total, 0, true, true);

        if let Some(dir) = chart_dir {
            if reuse_audio {
                audio.load_missing_samples(dir, &parsed.header.wav_table);
            } else {
                audio.load_samples(dir, &parsed.header.wav_table);
            }
        }

        // Determine BGA file path
        let mut bga_file = None;
        if let Some(dir) = chart_dir {
            for ev in &parsed.events {
                if let Some(ref bga_id) = ev.bga_base {
                    if let Some(fname) = parsed.header.bmp_table.get(bga_id) {
                        if !is_safe_relative_asset_path(fname) {
                            continue;
                        }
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

        let mut total_duration_ms = timeline.total_length_ms;

        let mut cached_duration = |path: &Path| -> Option<f64> {
            if let Some(&dur) = media_durations.get(path) {
                return dur;
            }
            let dur = bms_player::render::bga::query_media_duration_ms(path);
            media_durations.insert(path.to_path_buf(), dur);
            dur
        };

        // Check BGA video duration (wait until video finishes)
        if let Some(ref p) = bga_file {
            if is_video_file(p) {
                if let Some(dur) = cached_duration(p) {
                    total_duration_ms = total_duration_ms.max(dur);
                }
            }
        }

        // Check BGM audio files duration (wait until BGM finishes)
        if chart_dir.is_some() {
            // 같은 음원 ID가 수천 번 반복되므로 ID당 한 번만 ffprobe를 호출하고,
            // AudioEngine::load_samples가 이미 찾은 경로를 재사용해 중복 디스크 스캔을 방지한다.
            let mut seen_bgm_ids = std::collections::HashSet::new();
            for ev in &parsed.events {
                for bgm_id in &ev.bgm_wavs {
                    if !seen_bgm_ids.insert(bgm_id) {
                        continue;
                    }
                    if let Some(p) = audio.sample_path(bgm_id) {
                        if let Some(dur) = cached_duration(p) {
                            total_duration_ms = total_duration_ms.max(dur);
                        }
                    }
                }
            }
        }

        Ok((parsed, timeline, engine, bga_file, total_duration_ms))
    }

    /// 같은 차트를 처음부터 다시 시작한다. 오디오 스트림/샘플/미디어 길이 캐시와 하이스피드는 유지한다.
    fn restart(&mut self) {
        self.audio.stop_all();
        match Self::prepare_chart(
            &self.raw_text,
            &self.ext,
            self.chart_dir.as_deref(),
            &mut self.audio,
            &mut self.media_durations,
            true,
        ) {
            Ok((parsed, timeline, engine, bga_path, total_duration_ms)) => {
                self.current_bpm = parsed.header.base_bpm.abs();
                self.parsed = parsed;
                self.timeline = timeline;
                self.engine = engine;
                self.bga_path = bga_path;
                self.total_duration_ms = total_duration_ms;
                self.current_ms = 0.0;
                self.last_frame_time = Instant::now();
                self.last_bgm_row_idx = 0;
                self.last_bpm_row_idx = 0;
            }
            Err(err) => {
                eprintln!("[BMS] Failed to restart chart: {}", err);
            }
        }
    }
}

fn is_video_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            matches!(lower.as_str(), "mp4" | "webm" | "avi" | "wmv" | "mpg" | "mpeg")
        })
        .unwrap_or(false)
}

fn sync_session_bga(visual: &mut VisualRenderer, sess: &PlaySession) {
    visual.bga.stop();
    if let Some(ref path) = sess.bga_path {
        if is_video_file(path) {
            visual.bga.load_video(path, sess.current_ms);
        } else {
            visual.bga.load_image(path);
        }
    }
}

fn create_sample_demo_bms() -> String {
    "\
#TITLE SUPERNOVA HYPERDRIVE (DEMO)
#ARTIST Engine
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

fn spawn_bms_file_dialog() -> Receiver<Option<PathBuf>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        #[cfg(windows)]
        let selected = {
            use std::process::Command;
            let script = r#"[System.Reflection.Assembly]::LoadWithPartialName("System.Windows.Forms") | Out-Null
$top = New-Object System.Windows.Forms.Form -Property @{ TopMost = $true; ShowInTaskbar = $false; Opacity = 0 }
$f = New-Object System.Windows.Forms.OpenFileDialog
$f.Filter = "BMS Files (*.bms;*.bme;*.bml;*.pms)|*.bms;*.bme;*.bml;*.pms|All Files (*.*)|*.*"
$f.Title = "BMS 차트 파일 열기"
$f.RestoreDirectory = $true
try {
    if ($f.ShowDialog($top) -eq [System.Windows.Forms.DialogResult]::OK) {
        [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
        Write-Output $f.FileName
    }
} finally {
    $f.Dispose()
    $top.Dispose()
}"#;
            let mut cmd = Command::new("powershell");
            apply_no_window(&mut cmd);
            cmd.args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script]);
            cmd.output().ok().and_then(|output| {
                if !output.status.success() {
                    return None;
                }
                let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if path_str.is_empty() {
                    return None;
                }
                let p = PathBuf::from(path_str);
                p.is_file().then_some(p)
            })
        };
        #[cfg(not(windows))]
        let selected: Option<PathBuf> = None;
        let _ = tx.send(selected);
    });
    rx
}

fn load_bms_chart(path: &Path) -> Result<PlaySession, &'static str> {
    let bytes = fs::read(path).map_err(|_| "Failed to read BMS file")?;
    let decoded = decode_bms_bytes(&bytes).map_err(|_| "Failed to decode BMS file")?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bms");
    PlaySession::new(decoded, ext, path.parent())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 인자로 넘어온 첫 번째 실제 파일을 차트로 사용한다
    let initial_bms_path: Option<PathBuf> = env::args().skip(1).map(PathBuf::from).find(|p| p.is_file());

    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("BMS Player - Rust Edition")
        .with_inner_size(LogicalSize::new(CANVAS_WIDTH as f64, CANVAS_HEIGHT as f64))
        .with_min_inner_size(LogicalSize::new(640.0, 360.0))
        .build(&event_loop)?;

    let surface_texture = SurfaceTexture::new(CANVAS_WIDTH as u32, CANVAS_HEIGHT as u32, &window);
    let mut pixels = Pixels::new(CANVAS_WIDTH as u32, CANVAS_HEIGHT as u32, surface_texture)?;

    let mut visual = VisualRenderer::new();

    let mut scene = if let Some(ref path) = initial_bms_path {
        match load_bms_chart(path) {
            Ok(sess) => {
                sync_session_bga(&mut visual, &sess);
                AppScene::Playing(sess)
            }
            Err(err) => {
                eprintln!("[BMS] Failed to load {:?}: {}", path, err);
                AppScene::Standby
            }
        }
    } else {
        AppScene::Standby
    };

    // 오토플레이 전용이므로 눌린 레인은 없다 (키빔은 판정 이벤트로만 켜진다)
    let held_lanes = [false; 20];
    let mut cursor_canvas_pos = (0.0f64, 0.0f64);
    let mut window_size = (CANVAS_WIDTH as f64, CANVAS_HEIGHT as f64);
    let mut dialog_rx: Option<Receiver<Option<PathBuf>>> = None;

    event_loop.run(move |event, _, control_flow| {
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

                        let hit_events = sess.engine.drain_hit_events();
                        for (lane, grade) in &hit_events {
                            if *lane >= 20 {
                                continue;
                            }
                            let lw = if *lane == 0 || *lane == 10 { scratch_w } else { key_w };
                            let cx = lane_x_positions[*lane] + lw / 2;
                            let l_color = bms_player::render::procedural::ProceduralTextures::get_lane_color(sess.parsed.play_style, *lane);
                            visual.trigger_hit_explosion(cx, judge_y, *grade, l_color);
                            visual.trigger_key_down(*lane);
                        }

                        if !hit_events.is_empty() {
                            if let Some((grade, timing, _)) = sess.engine.judge.last_judge {
                                visual.trigger_judge_popup(grade, timing);
                            }
                        }

                        while sess.last_bgm_row_idx < sess.timeline.rows.len() {
                            let row = &sess.timeline.rows[sess.last_bgm_row_idx];
                            if row.time_ms <= sess.current_ms {
                                for bgm in &row.bgm_wavs {
                                    sess.audio.play_bgm(bgm);
                                }
                                sess.last_bgm_row_idx += 1;
                            } else {
                                break;
                            }
                        }

                        while sess.last_bpm_row_idx < sess.timeline.rows.len() {
                            let row = &sess.timeline.rows[sess.last_bpm_row_idx];
                            if row.time_ms <= sess.current_ms {
                                if let Some(b) = row.bpm_change {
                                    sess.current_bpm = b.abs();
                                }
                                sess.last_bpm_row_idx += 1;
                            } else {
                                break;
                            }
                        }
                        let curr_bpm = sess.current_bpm;

                        visual.render_frame(
                            sess.parsed.play_style,
                            &sess.timeline,
                            &sess.engine.notes,
                            sess.current_ms,
                            &sess.scroll,
                            &sess.engine.judge,
                            &held_lanes,
                            &sess.parsed.header.title,
                            &sess.parsed.header.artist,
                            curr_bpm,
                        );

                        // 자동 리플레이: 곡(노트, BGA 영상, BGM 음원) 종료 후 1.2초 뒤 자동으로 처음부터 다시 시작
                        let total_time = sess.total_duration_ms.max(sess.timeline.total_length_ms);
                        let video_playing = visual.bga.is_video_playing();
                        let bgm_playing = sess.audio.is_bgm_playing();

                        if !video_playing
                            && !bgm_playing
                            && total_time.is_finite()
                            && total_time > 0.0
                            && sess.current_ms >= total_time + 1200.0
                        {
                            sess.restart();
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
                // 비동기 파일 열기 다이얼로그 결과 폴링 (메인 이벤트 루프 정지 방지)
                let finished = if let Some(rx) = &dialog_rx {
                    match rx.try_recv() {
                        Ok(maybe_path) => {
                            if let Some(path) = maybe_path {
                                match load_bms_chart(&path) {
                                    Ok(new_sess) => {
                                        sync_session_bga(&mut visual, &new_sess);
                                        scene = AppScene::Playing(new_sess);
                                    }
                                    Err(err) => {
                                        eprintln!("[BMS] Failed to load {:?}: {}", path, err);
                                    }
                                }
                            }
                            true
                        }
                        Err(TryRecvError::Disconnected) => true,
                        Err(TryRecvError::Empty) => false,
                    }
                } else {
                    false
                };
                if finished {
                    dialog_rx = None;
                    window.request_redraw();
                }
                match &scene {
                    AppScene::Playing(_) => {
                        *control_flow = ControlFlow::Poll;
                        window.request_redraw();
                    }
                    AppScene::Standby => {
                        if dialog_rx.is_some() {
                            *control_flow = ControlFlow::WaitUntil(
                                Instant::now() + Duration::from_millis(33),
                            );
                        } else {
                            *control_flow = ControlFlow::Wait;
                        }
                    }
                }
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
                    window.request_redraw();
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
                    // 대기 화면은 아무 곳이나, 플레이 중에는 [다른 BMS 차트 불러오기] 버튼 영역(x: 760..=1240, y: 530..=570)만 반응
                    let clicked_open = match &scene {
                        AppScene::Standby => true,
                        AppScene::Playing(_) => {
                            cursor_canvas_pos.0 >= 760.0
                                && cursor_canvas_pos.0 <= 1240.0
                                && cursor_canvas_pos.1 >= 530.0
                                && cursor_canvas_pos.1 <= 570.0
                        }
                    };
                    if clicked_open && dialog_rx.is_none() {
                        dialog_rx = Some(spawn_bms_file_dialog());
                    }
                }
                WindowEvent::DroppedFile(path) => {
                    match load_bms_chart(&path) {
                        Ok(new_sess) => {
                            sync_session_bga(&mut visual, &new_sess);
                            scene = AppScene::Playing(new_sess);
                            window.request_redraw();
                        }
                        Err(err) => {
                            eprintln!("[BMS] Failed to load {:?}: {}", path, err);
                        }
                    }
                }
                WindowEvent::KeyboardInput {
                    input:
                        KeyboardInput {
                            virtual_keycode: Some(key),
                            state: ElementState::Pressed,
                            ..
                        },
                    ..
                } => match &mut scene {
                    AppScene::Standby => {
                        if key == VirtualKeyCode::Space || key == VirtualKeyCode::D {
                            match PlaySession::new(create_sample_demo_bms(), "bms", None) {
                                Ok(sess) => {
                                    sync_session_bga(&mut visual, &sess);
                                    scene = AppScene::Playing(sess);
                                    window.request_redraw();
                                }
                                Err(err) => {
                                    eprintln!("[BMS] Failed to load demo chart: {}", err);
                                }
                            }
                        }
                    }
                    AppScene::Playing(sess) => match key {
                        VirtualKeyCode::Key1 | VirtualKeyCode::F3 | VirtualKeyCode::LBracket => {
                            sess.scroll.high_speed = (sess.scroll.high_speed - 0.25).max(0.25);
                        }
                        VirtualKeyCode::Key2 | VirtualKeyCode::F4 | VirtualKeyCode::RBracket => {
                            sess.scroll.high_speed = (sess.scroll.high_speed + 0.25).min(10.0);
                        }
                        _ => {}
                    },
                },
                _ => {}
            },
            _ => {}
        }
    });
}
