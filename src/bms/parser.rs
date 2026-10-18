// BMS chart parser per spec/02-bms-format.md, spec/03-chart-timing.md, spec/04-lane-layouts.md

use crate::bms::style::{detect_play_style, map_channel_to_lane, ChannelNoteKind, PlayStyle};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteKind {
    Regular,
    Invisible,
    LongNoteStart,
    LongNoteEnd,
}

#[derive(Debug, Clone)]
pub struct LaneObject {
    pub lane: usize,
    pub kind: NoteKind,
    pub wav_id: String,
    pub is_ln_marker: bool, // Temporary flag during LN resolution
}

#[derive(Debug, Clone)]
pub struct MeasureEvent {
    pub measure: usize,
    /// Position in measure as rational fraction (slot_index, total_slots)
    pub fraction: (usize, usize),
    pub bgm_wavs: Vec<String>,
    pub lane_objects: Vec<LaneObject>,
    pub bga_base: Option<String>,
    pub bga_miss: Option<String>,
    pub bga_layer: Option<String>,
    pub bpm_change_hex: Option<f64>,
    pub bpm_change_table: Option<String>,
    pub stop_table: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BmsHeader {
    pub title: String,
    pub subtitle: String,
    pub artist: String,
    pub subartist: String,
    pub genre: String,
    pub base_bpm: f64,
    pub play_level: i32,
    pub rank: i32,
    pub rank_specified: bool,
    pub total: f64,
    pub total_specified: bool,
    pub difficulty: i32,
    pub difficulty_specified: bool,
    pub stagefile: String,
    pub backbmp: String,
    pub banner: String,
    pub lnobj: Option<String>,
    pub base62: bool,
    pub wav_table: HashMap<String, String>,
    pub bmp_table: HashMap<String, String>,
    pub bpm_table: HashMap<String, f64>,
    pub stop_table: HashMap<String, f64>,
}

impl Default for BmsHeader {
    fn default() -> Self {
        Self {
            title: String::new(),
            subtitle: String::new(),
            artist: String::new(),
            subartist: String::new(),
            genre: String::new(),
            base_bpm: 130.0,
            play_level: 0,
            rank: 2,
            rank_specified: false,
            total: 300.0,
            total_specified: false,
            difficulty: 2,
            difficulty_specified: false,
            stagefile: String::new(),
            backbmp: String::new(),
            banner: String::new(),
            lnobj: None,
            base62: false,
            wav_table: HashMap::new(),
            bmp_table: HashMap::new(),
            bpm_table: HashMap::new(),
            stop_table: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ParsedBms {
    pub header: BmsHeader,
    pub play_style: PlayStyle,
    pub measure_lengths: HashMap<usize, f64>,
    pub max_measure: usize,
    pub events: Vec<MeasureEvent>,
}

pub fn parse_bms(text: &str, file_ext: &str, allow_base62: bool) -> Result<ParsedBms, &'static str> {
    let mut header = BmsHeader::default();

    // First pass: detect #BASE 62 and whether 3-digit index mode is present
    let mut declared_base62 = false;
    let mut has_len3_index = false;
    let mut appeared_channels = HashSet::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            let upper = trimmed.to_ascii_uppercase();
            if upper.starts_with("#BASE 62") && allow_base62 {
                declared_base62 = true;
            }
            if upper.starts_with("#WAV") || upper.starts_with("#BMP") {
                let rest = &trimmed[4..];
                let idx: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
                if idx.len() == 3 {
                    has_len3_index = true;
                }
            }
            // Check data line channels
            if trimmed.len() >= 7 && trimmed.as_bytes()[6] == b':' {
                let bytes = trimmed.as_bytes();
                if bytes[1].is_ascii_digit() && bytes[2].is_ascii_digit() && bytes[3].is_ascii_digit() {
                    let ch_str = &trimmed[4..6];
                    if let Ok(ch) = ch_str.parse::<u8>() {
                        appeared_channels.insert(ch);
                    }
                }
            }
        }
    }

    header.base62 = declared_base62;

    let normalize_id = |id: &str, base62: bool| -> String {
        if base62 {
            id.to_string()
        } else {
            id.to_ascii_uppercase()
        }
    };

    // Track whether single-value headers were already parsed (first occurrence wins)
    let mut title_set = false;
    let mut subtitle_set = false;
    let mut artist_set = false;
    let mut subartist_set = false;
    let mut genre_set = false;
    let mut bpm_set = false;
    let mut playlevel_set = false;
    let mut stagefile_set = false;
    let mut backbmp_set = false;
    let mut banner_set = false;
    let mut lnobj_set = false;

    // Raw data lines storage: map (measure, channel) -> Vec<(slot_k, slot_total, value_str)>
    struct RawSlot {
        k: usize,
        n: usize,
        val: String,
    }
    let mut raw_channel_data: Vec<(usize, u8, RawSlot)> = Vec::new();
    let mut measure_lengths: HashMap<usize, f64> = HashMap::new();
    let mut max_measure_found: Option<usize> = None;

    for line in text.lines() {
        let trimmed = line.trim_start();
        if !trimmed.starts_with('#') {
            continue;
        }

        let line_content = &trimmed[1..];
        let _upper = line_content.to_ascii_uppercase();

        // 1. Data line: #MMMCC:DATA
        if line_content.len() >= 6 && line_content.as_bytes()[5] == b':' {
            let m_bytes = &line_content.as_bytes()[0..3];
            let _c_bytes = &line_content.as_bytes()[3..5];
            if m_bytes.iter().all(|b| b.is_ascii_digit()) {
                let m_num = line_content[0..3].parse::<usize>().unwrap();
                let ch_str = &line_content[3..5];
                if let Ok(ch_num) = ch_str.parse::<u8>() {
                    max_measure_found = Some(max_measure_found.map_or(m_num, |cur| cur.max(m_num)));

                    let data_part = &line_content[6..];
                    // Truncate at trailing whitespace or comment
                    let valid_data: String = data_part
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || (ch_num == 2 && (*c == '.' || *c == '-' || *c == 'e' || *c == 'E' || *c == '+')))
                        .collect();

                    if ch_num == 2 {
                        // Channel 02: measure length multiplier (float, single value)
                        if let Ok(l) = valid_data.parse::<f64>() {
                            measure_lengths.insert(m_num, l);
                        }
                        continue;
                    }

                    // Check channel recognition: 01, 03, 04, 06, 07, 08, 09, [1-6][1-9]
                    let is_recognized_channel = matches!(ch_num, 1 | 3 | 4 | 6 | 7 | 8 | 9)
                        || {
                            let a = ch_num / 10;
                            let b = ch_num % 10;
                            (1..=6).contains(&a) && (1..=9).contains(&b)
                        };

                    if !is_recognized_channel {
                        continue;
                    }

                    // Determine slot width: 2 or 3
                    let is_len3_eligible_channel = ch_num == 1 || {
                        let a = ch_num / 10;
                        matches!(a, 1 | 2 | 5 | 6)
                    };

                    let slot_width = if has_len3_index
                        && valid_data.len() % 3 == 0
                        && (valid_data.len() % 2 != 0 || is_len3_eligible_channel)
                    {
                        3
                    } else {
                        2
                    };

                    let total_slots = valid_data.len() / slot_width;
                    if total_slots == 0 {
                        continue;
                    }

                    for k in 0..total_slots {
                        let chunk = &valid_data[k * slot_width..(k + 1) * slot_width];
                        if chunk.chars().all(|c| c == '0') {
                            continue; // 00 or 000 is empty slot
                        }
                        raw_channel_data.push((
                            m_num,
                            ch_num,
                            RawSlot {
                                k,
                                n: total_slots,
                                val: normalize_id(chunk, header.base62),
                            },
                        ));
                    }
                    continue;
                }
            }
        }

        // 2. Headers
        let mut words = line_content.split_whitespace();
        let cmd = match words.next() {
            Some(w) => w.to_ascii_uppercase(),
            None => continue,
        };

        // Note: Spec 02 section 4 & T23:
        // "원본은 숫자형 헤더에서 공백이 2칸이면 무시한다. [원본 특성] #BPM  150 (공백 2칸) -> 무시됨"
        let raw_after_cmd = &line_content[cmd.len()..];
        let has_double_space_after_cmd = raw_after_cmd.starts_with("  ");

        let rest_of_line = raw_after_cmd.trim();

        if cmd == "BPM" && !has_double_space_after_cmd {
            if !bpm_set {
                if let Ok(val) = rest_of_line.parse::<f64>() {
                    header.base_bpm = val;
                    bpm_set = true;
                }
            }
        } else if cmd == "TITLE" {
            if !title_set {
                header.title = rest_of_line.to_string();
                title_set = true;
            }
        } else if cmd == "SUBTITLE" {
            if !subtitle_set {
                header.subtitle = rest_of_line.to_string();
                subtitle_set = true;
            }
        } else if cmd == "ARTIST" {
            if !artist_set {
                header.artist = rest_of_line.to_string();
                artist_set = true;
            }
        } else if cmd == "SUBARTIST" {
            if !subartist_set {
                header.subartist = rest_of_line.to_string();
                subartist_set = true;
            }
        } else if cmd == "GENRE" {
            if !genre_set {
                header.genre = rest_of_line.to_string();
                genre_set = true;
            }
        } else if cmd == "PLAYLEVEL" {
            if !playlevel_set {
                if let Ok(lvl) = rest_of_line.parse::<i32>() {
                    header.play_level = lvl;
                    playlevel_set = true;
                }
            }
        } else if cmd == "RANK" {
            if !header.rank_specified {
                if let Ok(r) = rest_of_line.parse::<i32>() {
                    header.rank = r;
                    header.rank_specified = true;
                }
            }
        } else if cmd == "TOTAL" {
            if !header.total_specified {
                if let Ok(tot) = rest_of_line.parse::<f64>() {
                    header.total = tot;
                    header.total_specified = true;
                }
            }
        } else if cmd == "DIFFICULTY" {
            if !header.difficulty_specified {
                if let Ok(d) = rest_of_line.parse::<i32>() {
                    header.difficulty = d;
                    header.difficulty_specified = true;
                }
            }
        } else if cmd == "STAGEFILE" {
            if !stagefile_set {
                header.stagefile = rest_of_line.to_string();
                stagefile_set = true;
            }
        } else if cmd == "BACKBMP" {
            if !backbmp_set {
                header.backbmp = rest_of_line.to_string();
                backbmp_set = true;
            }
        } else if cmd == "BANNER" {
            if !banner_set {
                header.banner = rest_of_line.to_string();
                banner_set = true;
            }
        } else if cmd == "LNOBJ" {
            if !lnobj_set {
                header.lnobj = Some(normalize_id(rest_of_line, header.base62));
                lnobj_set = true;
            }
        } else if cmd.starts_with("WAV") && cmd.len() > 3 {
            let idx = normalize_id(&cmd[3..], header.base62);
            header.wav_table.insert(idx, rest_of_line.to_string());
        } else if cmd.starts_with("BMP") && cmd.len() > 3 {
            let idx = normalize_id(&cmd[3..], header.base62);
            header.bmp_table.insert(idx, rest_of_line.to_string());
        } else if cmd.starts_with("BPM") && cmd.len() > 3 {
            let idx = normalize_id(&cmd[3..], header.base62);
            if let Ok(val) = rest_of_line.parse::<f64>() {
                header.bpm_table.insert(idx, val);
            }
        } else if cmd.starts_with("STOP") && cmd.len() > 4 {
            let idx = normalize_id(&cmd[4..], header.base62);
            if let Ok(val) = rest_of_line.parse::<f64>() {
                header.stop_table.insert(idx, val);
            }
        }
    }

    if max_measure_found.is_none() && raw_channel_data.is_empty() {
        return Err("No BMS data lines found");
    }

    let detected_style = detect_play_style(&appeared_channels, file_ext);
    // 1P-only player constraint: normalize double styles to 1P equivalents
    let play_style = match detected_style {
        PlayStyle::Style10Key => PlayStyle::Style5Key,
        PlayStyle::Style14Key => PlayStyle::Style7Key,
        other => other,
    };

    // Group raw slot items by (measure, rational_pos)
    // To represent rational position accurately without float precision loss:
    // reduce fraction k/n to gcd
    fn gcd(mut a: usize, mut b: usize) -> usize {
        while b != 0 {
            let t = b;
            b = a % b;
            a = t;
        }
        if a == 0 { 1 } else { a }
    }

    // Helper map: (measure, (reduced_num, reduced_den)) -> MeasureEventBuilder
    #[derive(Default)]
    struct EventBuilder {
        measure: usize,
        fraction: (usize, usize),
        bgms: Vec<String>,
        lane_objs: Vec<LaneObject>,
        bga_base: Option<String>,
        bga_miss: Option<String>,
        bga_layer: Option<String>,
        bpm_hex: Option<f64>,
        bpm_table: Option<String>,
        stop_table: Option<String>,
    }

    let mut event_map: BTreeMap<(usize, usize, usize), EventBuilder> = BTreeMap::new();

    for (m_num, ch_num, slot) in raw_channel_data {
        let g = gcd(slot.k, slot.n);
        let num = slot.k / g;
        let den = slot.n / g;
        let key = (m_num, num, den);

        let entry = event_map.entry(key).or_insert_with(|| EventBuilder {
            measure: m_num,
            fraction: (num, den),
            ..Default::default()
        });

        match ch_num {
            1 => {
                entry.bgms.push(slot.val);
            }
            3 => {
                // Direct BPM change (hex 2 chars)
                if let Ok(bpm_val) = u64::from_str_radix(&slot.val, 16) {
                    if bpm_val > 0 {
                        entry.bpm_hex = Some(bpm_val as f64);
                    }
                }
            }
            4 => {
                entry.bga_base = Some(slot.val);
            }
            6 => {
                entry.bga_miss = Some(slot.val);
            }
            7 => {
                entry.bga_layer = Some(slot.val);
            }
            8 => {
                entry.bpm_table = Some(slot.val);
            }
            9 => {
                entry.stop_table = Some(slot.val);
            }
            ch if (11..=69).contains(&ch) => {
                if let Some(mapping) = map_channel_to_lane(play_style, ch) {
                    let note_kind = match mapping.kind {
                        ChannelNoteKind::VisibleNote => NoteKind::Regular,
                        ChannelNoteKind::InvisibleNote => NoteKind::Invisible,
                        ChannelNoteKind::LongNoteMarker => NoteKind::LongNoteStart, // Initially marked as start
                    };
                    let incoming = LaneObject {
                        lane: mapping.lane,
                        kind: note_kind,
                        wav_id: slot.val,
                        is_ln_marker: mapping.kind == ChannelNoteKind::LongNoteMarker,
                    };

                    // Spec 02 Section 8: Collision resolution at exact same lane & position
                    // Rules:
                    // - Invisible note: keep both
                    // - LN marker: replaces non-invisible, keeps incoming
                    // - Regular note + existing LN marker: drop regular note
                    // - Regular note + existing regular: replace existing with incoming
                    // - Regular note + existing invisible: keep both
                    let mut replace_idx = None;
                    let mut drop_incoming = false;

                    for (idx, existing) in entry.lane_objs.iter().enumerate() {
                        if existing.lane == incoming.lane {
                            if incoming.kind == NoteKind::Invisible || existing.kind == NoteKind::Invisible {
                                // Keep both!
                                continue;
                            }
                            if incoming.is_ln_marker {
                                // LN marker replaces existing non-invisible
                                replace_idx = Some(idx);
                                break;
                            } else if existing.is_ln_marker {
                                // Incoming regular note is discarded
                                drop_incoming = true;
                                break;
                            } else {
                                // Regular note overwrites existing regular note
                                replace_idx = Some(idx);
                                break;
                            }
                        }
                    }

                    if !drop_incoming {
                        if let Some(idx) = replace_idx {
                            entry.lane_objs[idx] = incoming;
                        } else {
                            entry.lane_objs.push(incoming);
                        }
                    }
                } else {
                    // Unmapped note channel is read as BGM (spec/02 section 6)
                    entry.bgms.push(slot.val);
                }
            }
            _ => {}
        }
    }

    // Convert map to sorted events list
    let mut events: Vec<MeasureEvent> = event_map
        .into_values()
        .map(|b| MeasureEvent {
            measure: b.measure,
            fraction: b.fraction,
            bgm_wavs: b.bgms,
            lane_objects: b.lane_objs,
            bga_base: b.bga_base,
            bga_miss: b.bga_miss,
            bga_layer: b.bga_layer,
            bpm_change_hex: b.bpm_hex,
            bpm_change_table: b.bpm_table,
            stop_table: b.stop_table,
        })
        .collect();

    // Sort events by measure and fraction
    events.sort_by(|a, b| {
        a.measure
            .cmp(&b.measure)
            .then_with(|| (a.fraction.0 * b.fraction.1).cmp(&(b.fraction.0 * a.fraction.1)))
    });

    // -------------------------------------------------------------
    // Long note resolution (spec/02 section 7)
    // 1. 5x/6x markers: For each lane, pair start and next marker as end.
    //    Unpaired last marker becomes regular note.
    // -------------------------------------------------------------
    let mut active_ln_starts: HashMap<usize, (usize, usize)> = HashMap::new(); // lane -> (event_idx, obj_idx)

    for ev_idx in 0..events.len() {
        for obj_idx in 0..events[ev_idx].lane_objects.len() {
            let obj = &events[ev_idx].lane_objects[obj_idx];
            if obj.is_ln_marker {
                let lane = obj.lane;
                if let Some((prev_ev, prev_obj)) = active_ln_starts.remove(&lane) {
                    // Pair as End
                    events[ev_idx].lane_objects[obj_idx].kind = NoteKind::LongNoteEnd;
                    events[prev_ev].lane_objects[prev_obj].kind = NoteKind::LongNoteStart;
                } else {
                    // First marker -> potential Start
                    active_ln_starts.insert(lane, (ev_idx, obj_idx));
                }
            }
        }
    }

    // Unpaired 5x/6x markers become regular notes
    for (_, (ev_idx, obj_idx)) in active_ln_starts {
        events[ev_idx].lane_objects[obj_idx].kind = NoteKind::Regular;
    }

    // -------------------------------------------------------------
    // 2. #LNOBJ resolution (spec/02 section 7.2)
    //    For regular notes whose wav_id == lnobj:
    //    If the immediately preceding object in the same lane is a Regular note,
    //    that note becomes Start, and this LNOBJ note becomes End.
    // -------------------------------------------------------------
    if let Some(ref lnobj_id) = header.lnobj {
        let mut last_lane_obj: HashMap<usize, (usize, usize)> = HashMap::new(); // lane -> (event_idx, obj_idx)

        for ev_idx in 0..events.len() {
            for obj_idx in 0..events[ev_idx].lane_objects.len() {
                let obj = &events[ev_idx].lane_objects[obj_idx];
                let lane = obj.lane;
                if obj.kind == NoteKind::Regular && obj.wav_id == *lnobj_id {
                    // Check if immediately preceding object in this lane was a Regular note
                    if let Some((prev_ev, prev_obj)) = last_lane_obj.get(&lane) {
                        if events[*prev_ev].lane_objects[*prev_obj].kind == NoteKind::Regular {
                            events[*prev_ev].lane_objects[*prev_obj].kind = NoteKind::LongNoteStart;
                            events[ev_idx].lane_objects[obj_idx].kind = NoteKind::LongNoteEnd;
                        }
                    }
                }
                last_lane_obj.insert(lane, (ev_idx, obj_idx));
            }
        }
    }

    // -------------------------------------------------------------
    // Post-processing (spec/02 section 9):
    // If measure 0 contains any non-transparent note, insert an empty 4/4 measure at the front
    // (all measure numbers increment by 1).
    // -------------------------------------------------------------
    let has_non_transparent_note_in_m0 = events.iter().any(|ev| {
        ev.measure == 0 && ev.lane_objects.iter().any(|o| o.kind != NoteKind::Invisible)
    });

    if has_non_transparent_note_in_m0 {
        for ev in &mut events {
            ev.measure += 1;
        }
        let mut shifted_lengths = HashMap::new();
        for (m, l) in measure_lengths {
            shifted_lengths.insert(m + 1, l);
        }
        // Prepended empty measure 0 has length 1.0
        shifted_lengths.insert(0, 1.0);
        measure_lengths = shifted_lengths;
    }

    let max_measure = events
        .iter()
        .map(|e| e.measure)
        .chain(measure_lengths.keys().copied())
        .max()
        .unwrap_or(0);

    Ok(ParsedBms {
        header,
        play_style,
        measure_lengths,
        max_measure,
        events,
    })
}

impl ParsedBms {
    /// Applies real-world chart compensations per spec/09 sections 4 & 5
    pub fn apply_compensations(&mut self, chart_dir: Option<&std::path::Path>) {
        // 1. BGM compensation (spec/09 section 4)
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

        // 2. Video BGA compensation (spec/09 section 5)
        let has_any_bga = self.events.iter().any(|ev| ev.bga_base.is_some() || ev.bga_layer.is_some());
        if !has_any_bga {
            let mut selected_bga_id: Option<String> = None;

            for (id, file_path) in &self.header.bmp_table {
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
                            for entry in entries.flatten() {
                                let p = entry.path();
                                if p.is_file() {
                                    if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
                                        if ext.eq_ignore_ascii_case("mp4") || ext.eq_ignore_ascii_case("webm") {
                                            if let Some(fname) = p.file_name().and_then(|s| s.to_str()) {
                                                let auto_id = "__AUTO_BGA__".to_string();
                                                self.header.bmp_table.insert(auto_id.clone(), fname.to_string());
                                                selected_bga_id = Some(auto_id);
                                                break;
                                            }
                                        }
                                    }
                                }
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

