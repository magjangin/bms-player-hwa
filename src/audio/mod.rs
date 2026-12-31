// Audio manager with multi-format fallback and polyphonic playback using rodio

use crate::bms::is_safe_relative_asset_path;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 단일 오디오 샘플 메모리 상한 (256 MiB): 손상/거대 파일로 인한 OOM 방지
const MAX_SAMPLE_BYTES: u64 = 256 * 1024 * 1024;
/// 하위 디렉터리 재귀 탐색 최대 깊이 (심볼릭 링크/순환 정션 방지)
const MAX_SEARCH_DEPTH: usize = 16;

struct ArcBytes(Arc<[u8]>);

impl AsRef<[u8]> for ArcBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

pub struct AudioEngine {
    _stream: Option<OutputStream>,
    stream_handle: Option<OutputStreamHandle>,
    // Cached raw audio file bytes: wav_id -> Arc<[u8]> (shared zero-copy across hits)
    sample_data: HashMap<String, Arc<[u8]>>,
    // Resolved sample paths: wav_id -> PathBuf (avoids repeated recursive scans)
    sample_paths: HashMap<String, PathBuf>,
    // Original wav_table filename per loaded id (for safe cache reuse across restarts)
    sample_names: HashMap<String, String>,
    // Active sinks for looping or stop management
    active_sinks: Vec<Sink>,
    bgm_sinks: Vec<Sink>,
    pub master_vol: f32, // 0.0 .. 1.0
    pub keysound_vol: f32,
    pub bgm_vol: f32,
    pub playback_speed: f32, // 음악 배속 s = 2^(k/12)
}

impl AudioEngine {
    pub fn new() -> Self {
        let (stream, stream_handle) = match OutputStream::try_default() {
            Ok((s, h)) => (Some(s), Some(h)),
            Err(e) => {
                eprintln!("[Audio] Warning: Failed to open default audio output: {:?}", e);
                (None, None)
            }
        };

        Self {
            _stream: stream,
            stream_handle,
            sample_data: HashMap::new(),
            sample_paths: HashMap::new(),
            sample_names: HashMap::new(),
            active_sinks: Vec::new(),
            bgm_sinks: Vec::new(),
            master_vol: 0.5,
            keysound_vol: 1.0,
            bgm_vol: 1.0,
            playback_speed: 1.0,
        }
    }

    /// 이미 로드된 음원의 실제 파일 경로를 반환한다.
    pub fn sample_path(&self, wav_id: &str) -> Option<&Path> {
        self.sample_paths.get(wav_id).map(|p| p.as_path())
    }

    /// Load and cache sound samples (indexes subdirectories once on first miss)
    pub fn load_samples(&mut self, base_dir: &Path, wav_table: &HashMap<String, String>) {
        self.load_samples_inner(base_dir, wav_table, false);
    }

    /// 이미 같은 파일명으로 로드된 음원은 건너뛰고 새 항목/변경 항목만 읽는다 (자동 리플레이용).
    pub fn load_missing_samples(&mut self, base_dir: &Path, wav_table: &HashMap<String, String>) {
        self.load_samples_inner(base_dir, wav_table, true);
    }

    fn load_samples_inner(
        &mut self,
        base_dir: &Path,
        wav_table: &HashMap<String, String>,
        skip_unchanged: bool,
    ) {
        let exts = [".wav", ".ogg", ".flac", ".mp3"];
        let mut dir_index: Option<HashMap<String, PathBuf>> = None;

        for (id, filename) in wav_table {
            if skip_unchanged
                && self.sample_data.contains_key(id)
                && self.sample_names.get(id).is_some_and(|prev| prev == filename)
            {
                continue;
            }
            if !is_safe_relative_asset_path(filename) {
                eprintln!("[Audio] Skipping unsafe sample path for #{}: {:?}", id, filename);
                continue;
            }
            let direct_path = base_dir.join(filename);
            let found = if direct_path.is_file() {
                Some(direct_path)
            } else if let Some(stem) = Path::new(filename).file_stem().and_then(|s| s.to_str()) {
                let alt = exts
                    .iter()
                    .map(|ext| base_dir.join(format!("{}{}", stem, ext)))
                    .find(|p| p.is_file());
                alt.or_else(|| {
                    let index = dir_index.get_or_insert_with(|| {
                        let mut map = HashMap::new();
                        Self::build_audio_index(base_dir, &exts, &mut map, 0);
                        map
                    });
                    index.get(&stem.to_ascii_lowercase()).cloned()
                })
            } else {
                None
            };

            if let Some(path) = found {
                if let Ok(f) = File::open(&path) {
                    if let Ok(meta) = f.metadata() {
                        if meta.len() > MAX_SAMPLE_BYTES {
                            eprintln!(
                                "[Audio] Skipping oversized sample {:?} ({} bytes > limit {})",
                                path,
                                meta.len(),
                                MAX_SAMPLE_BYTES
                            );
                            continue;
                        }
                    }
                    let mut buf = Vec::new();
                    if f.take(MAX_SAMPLE_BYTES.saturating_add(1)).read_to_end(&mut buf).is_ok()
                        && (buf.len() as u64) <= MAX_SAMPLE_BYTES
                    {
                        self.sample_paths.insert(id.clone(), path);
                        self.sample_data.insert(id.clone(), Arc::from(buf));
                        self.sample_names.insert(id.clone(), filename.clone());
                    }
                }
            }
        }
    }

    fn build_audio_index(dir: &Path, exts: &[&str], map: &mut HashMap<String, PathBuf>, depth: usize) {
        if depth > MAX_SEARCH_DEPTH {
            return;
        }
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            if ft.is_file() {
                if let (Some(f_stem), Some(f_ext)) = (
                    path.file_stem().and_then(|s| s.to_str()),
                    path.extension().and_then(|s| s.to_str()),
                ) {
                    let with_dot = format!(".{}", f_ext.to_ascii_lowercase());
                    if exts.contains(&with_dot.as_str()) {
                        map.entry(f_stem.to_ascii_lowercase()).or_insert(path);
                    }
                }
            } else if ft.is_dir() {
                Self::build_audio_index(&path, exts, map, depth + 1);
            }
        }
    }

    /// Find sound file with case insensitivity, extension fallback, and recursive subfolder search
    pub fn find_sound_file(base_dir: &Path, filename: &str, exts: &[&str]) -> Option<PathBuf> {
        if !is_safe_relative_asset_path(filename) {
            return None;
        }
        let direct_path = base_dir.join(filename);
        if direct_path.is_file() {
            return Some(direct_path);
        }

        // Try same name with other audio extensions
        let stem = Path::new(filename).file_stem()?.to_str()?;
        for ext in exts {
            let alt_path = base_dir.join(format!("{}{}", stem, ext));
            if alt_path.is_file() {
                return Some(alt_path);
            }
        }

        // Recursive search in subdirectories
        Self::recursive_find(base_dir, stem, exts, 0)
    }

    fn recursive_find(dir: &Path, stem: &str, exts: &[&str], depth: usize) -> Option<PathBuf> {
        if depth > MAX_SEARCH_DEPTH {
            return None;
        }
        let entries = std::fs::read_dir(dir).ok()?;
        let stem_lower = stem.to_ascii_lowercase();

        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            if ft.is_file() {
                if let Some(f_stem) = path.file_stem().and_then(|s| s.to_str()) {
                    if f_stem.to_ascii_lowercase() == stem_lower {
                        if let Some(f_ext) = path.extension().and_then(|s| s.to_str()) {
                            let with_dot = format!(".{}", f_ext.to_ascii_lowercase());
                            if exts.contains(&with_dot.as_str()) {
                                return Some(path);
                            }
                        }
                    }
                }
            } else if ft.is_dir() {
                if let Some(found) = Self::recursive_find(&path, stem, exts, depth + 1) {
                    return Some(found);
                }
            }
        }

        None
    }

    pub fn play_keysound(&mut self, wav_id: &str) {
        let vol = self.master_vol * self.keysound_vol;
        self.play_sound(wav_id, vol);
    }

    pub fn play_bgm(&mut self, wav_id: &str) {
        let vol = self.master_vol * self.bgm_vol;
        let safe_vol = if vol.is_finite() { vol.clamp(0.0, 2.0) } else { 0.0 };
        let safe_speed = if self.playback_speed.is_finite() {
            self.playback_speed.clamp(0.05, 8.0)
        } else {
            1.0
        };
        let handle = match &self.stream_handle {
            Some(h) => h,
            None => return,
        };

        if let Some(data) = self.sample_data.get(wav_id) {
            let cursor = Cursor::new(ArcBytes(Arc::clone(data)));
            if let Ok(source) = Decoder::new(cursor) {
                if let Ok(sink) = Sink::try_new(handle) {
                    sink.set_volume(safe_vol);
                    sink.set_speed(safe_speed);
                    sink.append(source);
                    self.bgm_sinks.push(sink);
                }
            }
        }
    }

    pub fn is_bgm_playing(&mut self) -> bool {
        self.bgm_sinks.retain(|s| !s.empty());
        !self.bgm_sinks.is_empty()
    }

    fn play_sound(&mut self, wav_id: &str, volume: f32) {
        let safe_vol = if volume.is_finite() { volume.clamp(0.0, 2.0) } else { 0.0 };
        let safe_speed = if self.playback_speed.is_finite() {
            self.playback_speed.clamp(0.05, 8.0)
        } else {
            1.0
        };
        let handle = match &self.stream_handle {
            Some(h) => h,
            None => return,
        };

        if let Some(data) = self.sample_data.get(wav_id) {
            let cursor = Cursor::new(ArcBytes(Arc::clone(data)));
            if let Ok(source) = Decoder::new(cursor) {
                if let Ok(sink) = Sink::try_new(handle) {
                    sink.set_volume(safe_vol);
                    sink.set_speed(safe_speed);
                    sink.append(source);
                    sink.detach();
                }
            }
        }
    }

    pub fn stop_all(&mut self) {
        for sink in &self.bgm_sinks {
            sink.stop();
        }
        self.bgm_sinks.clear();
        for sink in &self.active_sinks {
            sink.stop();
        }
        self.active_sinks.clear();
    }
}
