use crate::bms::parser::types::{MeasureEvent, ParsedBms};
use std::collections::HashSet;

impl ParsedBms {
    /// Applies real-world chart compensations
    pub fn apply_compensations(&mut self, chart_dir: Option<&std::path::Path>) {
        // 1. BGM compensation
        let has_any_bgm = self.events.iter().any(|ev| !ev.bgm_wavs.is_empty());
        if !has_any_bgm {
            let mut used_in_lanes = HashSet::new();
            for ev in &self.events {
                for obj in &ev.lane_objects {
                    used_in_lanes.insert(obj.wav_id.clone());
                }
            }

            let mut unused_wavs: Vec<(String, String)> = self
                .header
                .wav_table
                .iter()
                .filter(|(id, _)| !used_in_lanes.contains(*id))
                .map(|(id, path)| (id.clone(), path.clone()))
                .collect();
            unused_wavs.sort_by(|a, b| a.0.cmp(&b.0));

            let mut selected_bgm_id: Option<String> = None;

            for (id, file_path) in &unused_wavs {
                let lower = file_path.to_ascii_lowercase();
                let stem = std::path::Path::new(&lower)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                if stem.contains("music") || stem.contains("bgm") || stem.contains("song") || stem.contains("track") {
                    selected_bgm_id = Some(id.clone());
                    break;
                }
            }

            if selected_bgm_id.is_none() && unused_wavs.len() == 1 {
                selected_bgm_id = Some(unused_wavs[0].0.clone());
            }

            if selected_bgm_id.is_none() {
                if let Some(dir) = chart_dir {
                    let candidates = [
                        "music.ogg", "music.wav", "music.mp3", "music.flac",
                        "bgm.ogg", "bgm.wav", "bgm.mp3", "song.ogg", "song.mp3",
                    ];
                    for cand in &candidates {
                        let cand_path = dir.join(cand);
                        if cand_path.is_file() {
                            let auto_id = "__AUTO_BGM__".to_string();
                            self.header.wav_table.insert(auto_id.clone(), cand.to_string());
                            selected_bgm_id = Some(auto_id);
                            break;
                        }
                    }
                }
            }

            if let Some(bgm_id) = selected_bgm_id {
                let m0_event = self.events.iter_mut().find(|ev| ev.measure == 0 && ev.fraction == (0, 1));
                if let Some(ev) = m0_event {
                    ev.bgm_wavs.push(bgm_id);
                } else {
                    let new_ev = MeasureEvent {
                        measure: 0,
                        fraction: (0, 1),
                        bgm_wavs: vec![bgm_id],
                        lane_objects: Vec::new(),
                        bga_base: None,
                        bga_miss: None,
                        bga_layer: None,
                        bpm_change_hex: None,
                        bpm_change_table: None,
                        stop_table: None,
                    };
                    self.events.insert(0, new_ev);
                }
            }
        }

        // 2. Video BGA compensation
        let has_any_bga = self.events.iter().any(|ev| ev.bga_base.is_some() || ev.bga_layer.is_some());
        if !has_any_bga {
            let mut selected_bga_id: Option<String> = None;

            let mut bmp_entries: Vec<(&String, &String)> = self.header.bmp_table.iter().collect();
            bmp_entries.sort_by(|a, b| a.0.cmp(b.0));
            for (id, file_path) in bmp_entries {
                let lower = file_path.to_ascii_lowercase();
                if lower.ends_with(".mp4") || lower.ends_with(".mpg") || lower.ends_with(".mpeg")
                    || lower.ends_with(".avi") || lower.ends_with(".wmv") || lower.ends_with(".webm")
                {
                    selected_bga_id = Some(id.clone());
                    break;
                }
            }

            if selected_bga_id.is_none() {
                if let Some(dir) = chart_dir {
                    let video_candidates = [
                        "video.mp4", "bga.mp4", "movie.mp4", "bg.mp4", "bga.wmv", "video.wmv",
                        "video.webm", "thumbnail.png", "thumbnail.jpg", "stagefile.png", "stagefile.bmp",
                    ];
                    for cand in &video_candidates {
                        let cand_path = dir.join(cand);
                        if cand_path.is_file() {
                            let auto_id = "__AUTO_BGA__".to_string();
                            self.header.bmp_table.insert(auto_id.clone(), cand.to_string());
                            selected_bga_id = Some(auto_id);
                            break;
                        }
                    }

                    if selected_bga_id.is_none() {
                        if let Ok(entries) = std::fs::read_dir(dir) {
                            let mut found_files: Vec<String> = entries
                                .flatten()
                                .filter_map(|entry| {
                                    let p = entry.path();
                                    if !p.is_file() {
                                        return None;
                                    }
                                    let ext = p.extension()?.to_str()?;
                                    if ext.eq_ignore_ascii_case("mp4") || ext.eq_ignore_ascii_case("webm") {
                                        // "._bga.mp4": 맥이 남기는 부속 파일. 이름순 맨 앞이라 진짜 영상 대신 골라진다.
                                        p.file_name()?.to_str().filter(|s| !s.starts_with("._")).map(|s| s.to_string())
                                    } else {
                                        None
                                    }
                                })
                                .collect();
                            found_files.sort();
                            if let Some(fname) = found_files.into_iter().next() {
                                let auto_id = "__AUTO_BGA__".to_string();
                                self.header.bmp_table.insert(auto_id.clone(), fname);
                                selected_bga_id = Some(auto_id);
                            }
                        }
                    }
                }
            }

            if let Some(bga_id) = selected_bga_id {
                let m0_event = self.events.iter_mut().find(|ev| ev.measure == 0 && ev.fraction == (0, 1));
                if let Some(ev) = m0_event {
                    ev.bga_base = Some(bga_id);
                } else {
                    let new_ev = MeasureEvent {
                        measure: 0,
                        fraction: (0, 1),
                        bgm_wavs: Vec::new(),
                        lane_objects: Vec::new(),
                        bga_base: Some(bga_id),
                        bga_miss: None,
                        bga_layer: None,
                        bpm_change_hex: None,
                        bpm_change_table: None,
                        stop_table: None,
                    };
                    self.events.insert(0, new_ev);
                }
            }
        }
    }
}
