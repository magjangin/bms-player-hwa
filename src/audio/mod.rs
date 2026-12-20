// Audio manager with multi-format fallback and polyphonic playback using rodio

use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
            active_sinks: Vec::new(),
            bgm_sinks: Vec::new(),
            master_vol: 0.5,
            keysound_vol: 1.0,
            bgm_vol: 1.0,
            playback_speed: 1.0,
        }
    }

    /// Load and cache sound samples (indexes subdirectories once on first miss)
    pub fn load_samples(&mut self, base_dir: &Path, wav_table: &HashMap<String, String>) {
        let exts = [".wav", ".ogg", ".flac", ".mp3"];
        let mut dir_index: Option<HashMap<String, PathBuf>> = None;

        for (id, filename) in wav_table {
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
                        Self::build_audio_index(base_dir, &exts, &mut map);
                        map
                    });
                    index.get(&stem.to_ascii_lowercase()).cloned()
                })
            } else {
                None
            };

            if let Some(path) = found {
                if let Ok(mut f) = File::open(&path) {
                    let mut buf = Vec::new();
                    if f.read_to_end(&mut buf).is_ok() {
                        self.sample_data.insert(id.clone(), Arc::from(buf));
                    }
                }
            }
        }
    }

    fn build_audio_index(dir: &Path, exts: &[&str], map: &mut HashMap<String, PathBuf>) {
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let (Some(f_stem), Some(f_ext)) = (
                    path.file_stem().and_then(|s| s.to_str()),
                    path.extension().and_then(|s| s.to_str()),
                ) {
                    let with_dot = format!(".{}", f_ext.to_ascii_lowercase());
                    if exts.contains(&with_dot.as_str()) {
                        map.entry(f_stem.to_ascii_lowercase()).or_insert(path);
                    }
                }
            } else if path.is_dir() {
                Self::build_audio_index(&path, exts, map);
            }
        }
    }

    /// Find sound file with case insensitivity, extension fallback, and recursive subfolder search
    pub fn find_sound_file(base_dir: &Path, filename: &str, exts: &[&str]) -> Option<PathBuf> {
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
        Self::recursive_find(base_dir, stem, exts)
    }

    fn recursive_find(dir: &Path, stem: &str, exts: &[&str]) -> Option<PathBuf> {
        let entries = std::fs::read_dir(dir).ok()?;
        let stem_lower = stem.to_ascii_lowercase();

        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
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
            } else if path.is_dir() {
                if let Some(found) = Self::recursive_find(&path, stem, exts) {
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
        let handle = match &self.stream_handle {
            Some(h) => h,
            None => return,
        };

        if let Some(data) = self.sample_data.get(wav_id) {
            let cursor = Cursor::new(ArcBytes(Arc::clone(data)));
            if let Ok(source) = Decoder::new(cursor) {
                if let Ok(sink) = Sink::try_new(handle) {
                    sink.set_volume(vol);
                    sink.set_speed(self.playback_speed);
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
        let handle = match &self.stream_handle {
            Some(h) => h,
            None => return,
        };

        if let Some(data) = self.sample_data.get(wav_id) {
            let cursor = Cursor::new(ArcBytes(Arc::clone(data)));
            if let Ok(source) = Decoder::new(cursor) {
                if let Ok(sink) = Sink::try_new(handle) {
                    sink.set_volume(volume);
                    sink.set_speed(self.playback_speed);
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
