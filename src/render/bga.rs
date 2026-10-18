use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;

pub const BGA_WIDTH: usize = 480;
pub const BGA_HEIGHT: usize = 480;
const FRAME_BYTES: usize = BGA_WIDTH * BGA_HEIGHT * 4;

pub struct BgaPlayer {
    current_frame: Vec<u8>,
    has_image: bool,
    video_thread: Option<thread::JoinHandle<()>>,
    frame_rx: Option<Receiver<Vec<u8>>>,
    video_child: Option<Arc<Mutex<Child>>>,
    active_video_path: Option<PathBuf>,
    is_video_streaming: bool,
    video_eof: bool,
}

impl BgaPlayer {
    pub fn new() -> Self {
        Self {
            current_frame: vec![0; FRAME_BYTES],
            has_image: false,
            video_thread: None,
            frame_rx: None,
            video_child: None,
            active_video_path: None,
            is_video_streaming: false,
            video_eof: false,
        }
    }

    /// Loads a static image into the 480x480 letterboxed buffer
    pub fn load_image(&mut self, path: &Path) -> bool {
        if !path.is_file() {
            return false;
        }

        if let Ok(img) = image::open(path) {
            let rgba = img.to_rgba8();
            self.rescale_to_buffer(&rgba, img.width(), img.height());
            self.has_image = true;
            return true;
        }
        false
    }

    /// Rescales and letterboxes an RGBA image into the 480x480 frame buffer
    fn rescale_to_buffer(&mut self, src_rgba: &[u8], src_w: u32, src_h: u32) {
        self.current_frame.fill(0); // Black background

        if src_w == 0 || src_h == 0 {
            return;
        }

        // Maintain aspect ratio inside 480x480
        let scale = (BGA_WIDTH as f32 / src_w as f32).min(BGA_HEIGHT as f32 / src_h as f32);
        let dst_w = ((src_w as f32 * scale).round() as usize).clamp(1, BGA_WIDTH);
        let dst_h = ((src_h as f32 * scale).round() as usize).clamp(1, BGA_HEIGHT);

        let offset_x = (BGA_WIDTH - dst_w) / 2;
        let offset_y = (BGA_HEIGHT - dst_h) / 2;

        for dy in 0..dst_h {
            let sy = (dy as f32 / scale) as u32;
            if sy >= src_h {
                continue;
            }
            let target_y = offset_y + dy;
            let target_row_start = (target_y * BGA_WIDTH + offset_x) * 4;

            for dx in 0..dst_w {
                let sx = (dx as f32 / scale) as u32;
                if sx >= src_w {
                    continue;
                }
                let src_idx = ((sy * src_w + sx) * 4) as usize;
                let dst_idx = target_row_start + dx * 4;

                if src_idx + 3 < src_rgba.len() && dst_idx + 3 < self.current_frame.len() {
                    self.current_frame[dst_idx..dst_idx + 4]
                        .copy_from_slice(&src_rgba[src_idx..src_idx + 4]);
                }
            }
        }
    }

    /// Starts streaming video frames using ffmpeg pipeline if available
    pub fn load_video(&mut self, video_path: &Path, start_offset_ms: f64) -> bool {
        self.stop();

        if !video_path.is_file() {
            return false;
        }

        // First check for thumbnail.png / thumbnail.jpg in the same directory for instant display
        if let Some(parent) = video_path.parent() {
            let thumb_candidates = ["thumbnail.png", "thumbnail.jpg", "stagefile.png", "banner.png"];
            for cand in &thumb_candidates {
                let p = parent.join(cand);
                if p.is_file() {
                    self.load_image(&p);
                    break;
                }
            }
        }

        // Look for ffmpeg binary
        let ffmpeg_candidates = [
            "C:\\ffmpeg\\bin\\ffmpeg.exe",
            "ffmpeg.exe",
            "ffmpeg",
        ];

        let mut ffmpeg_exe = None;
        for exe in &ffmpeg_candidates {
            if Path::new(exe).is_file() {
                ffmpeg_exe = Some(exe.to_string());
                break;
            }
            // Check if available on system PATH
            if let Ok(output) = Command::new(exe).arg("-version").output() {
                if output.status.success() {
                    ffmpeg_exe = Some(exe.to_string());
                    break;
                }
            }
        }

        let ffmpeg_bin = match ffmpeg_exe {
            Some(bin) => bin,
            None => {
                // If ffmpeg is not available, we keep the static thumbnail if present
                self.active_video_path = Some(video_path.to_path_buf());
                return self.has_image;
            }
        };

        let start_sec = (start_offset_ms / 1000.0).max(0.0);
        let start_sec_str = format!("{:.3}", start_sec);

        // Run ffmpeg process: scale=480:480 with letterbox, raw RGBA to stdout
        let mut cmd = Command::new(ffmpeg_bin);
        if start_sec > 0.05 {
            cmd.args(&["-ss", &start_sec_str]);
        }
        cmd.args(&[
            "-re",
            "-i",
        ]);
        cmd.arg(video_path);
        cmd.args(&[
            "-vf",
            "scale=480:480:force_original_aspect_ratio=decrease,pad=480:480:(ow-iw)/2:(oh-ih)/2",
            "-pix_fmt",
            "rgba",
            "-f",
            "rawvideo",
            "-r",
            "30",
            "-v",
            "error",
            "-",
        ]);
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::null());

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(_) => return self.has_image,
        };

        let stdout = match child.stdout.take() {
            Some(out) => out,
            None => return self.has_image,
        };

        let child_arc = Arc::new(Mutex::new(child));
        self.video_child = Some(child_arc.clone());
        self.active_video_path = Some(video_path.to_path_buf());

        let (tx, rx) = channel::<Vec<u8>>();
        self.frame_rx = Some(rx);

        // Background frame reader thread
        self.video_thread = Some(thread::spawn(move || {
            let mut reader = stdout;
            let mut buf = vec![0u8; FRAME_BYTES];

            loop {
                match reader.read_exact(&mut buf) {
                    Ok(_) => {
                        if tx.send(buf.clone()).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        }));

        self.is_video_streaming = true;
        self.video_eof = false;
        self.has_image = true;
        true
    }

    /// Pulls the latest decoded video frame into current buffer
    pub fn update(&mut self) {
        if let Some(ref rx) = self.frame_rx {
            let mut newest = None;
            let mut disconnected = false;
            loop {
                match rx.try_recv() {
                    Ok(frame) => newest = Some(frame),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            if let Some(frame) = newest {
                self.current_frame = frame;
                self.has_image = true;
            }
            if disconnected {
                self.video_eof = true;
            }
        }
    }

    /// Returns true if video stream is currently active and has not finished
    pub fn is_video_playing(&self) -> bool {
        self.is_video_streaming && !self.video_eof
    }

    /// Stops video stream and cleans up ffmpeg child process
    pub fn stop(&mut self) {
        self.is_video_streaming = false;
        self.video_eof = true;
        if let Some(child_arc) = self.video_child.take() {
            if let Ok(mut child) = child_arc.lock() {
                let _ = child.kill();
            }
        }
        self.frame_rx = None;
        if let Some(handle) = self.video_thread.take() {
            let _ = handle.join();
        }
    }

    /// Returns the RGBA 480x480 frame buffer if available
    pub fn frame_data(&self) -> Option<&[u8]> {
        if self.has_image {
            Some(&self.current_frame)
        } else {
            None
        }
    }
}

/// Queries total duration of a media file (video or audio) in milliseconds
pub fn query_media_duration_ms(path: &Path) -> Option<f64> {
    if !path.is_file() {
        return None;
    }

    // 1. Try ffprobe (fastest and most accurate for all video/audio formats)
    let ffprobe_candidates = [
        "C:\\ffmpeg\\bin\\ffprobe.exe",
        "ffprobe.exe",
        "ffprobe",
    ];

    for exe in &ffprobe_candidates {
        if Path::new(exe).is_file() || Command::new(exe).arg("-version").output().is_ok() {
            if let Ok(output) = Command::new(exe)
                .args(&[
                    "-v", "error",
                    "-show_entries", "format=duration",
                    "-of", "default=noprint_wrappers=1:nokey=1",
                ])
                .arg(path)
                .output()
            {
                if output.status.success() {
                    let s = String::from_utf8_lossy(&output.stdout);
                    if let Ok(sec) = s.trim().parse::<f64>() {
                        if sec > 0.0 {
                            return Some(sec * 1000.0);
                        }
                    }
                }
            }
            break;
        }
    }

    // 2. Fallback: try ffmpeg -i <path> (parses "Duration: HH:MM:SS.ss")
    let ffmpeg_candidates = [
        "C:\\ffmpeg\\bin\\ffmpeg.exe",
        "ffmpeg.exe",
        "ffmpeg",
    ];

    for exe in &ffmpeg_candidates {
        if Path::new(exe).is_file() || Command::new(exe).arg("-version").output().is_ok() {
            if let Ok(output) = Command::new(exe)
                .arg("-i")
                .arg(path)
                .output()
            {
                let err_str = String::from_utf8_lossy(&output.stderr);
                if let Some(pos) = err_str.find("Duration: ") {
                    let rest = &err_str[pos + 10..];
                    let time_part = rest.split(',').next().unwrap_or("").trim();
                    let parts: Vec<&str> = time_part.split(':').collect();
                    if parts.len() == 3 {
                        if let (Ok(h), Ok(m), Ok(s)) = (
                            parts[0].parse::<f64>(),
                            parts[1].parse::<f64>(),
                            parts[2].parse::<f64>(),
                        ) {
                            let total_sec = h * 3600.0 + m * 60.0 + s;
                            if total_sec > 0.0 {
                                return Some(total_sec * 1000.0);
                            }
                        }
                    }
                }
            }
            break;
        }
    }

    // 3. Fallback for audio: rodio decoder duration
    if let Ok(file) = File::open(path) {
        if let Ok(decoder) = rodio::Decoder::new(BufReader::new(file)) {
            use rodio::Source;
            if let Some(dur) = decoder.total_duration() {
                return Some(dur.as_secs_f64() * 1000.0);
            }
        }
    }

    None
}

impl Drop for BgaPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}
