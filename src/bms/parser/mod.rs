// BMS chart parser

mod compensation;
mod events;
mod types;

pub use types::{BmsHeader, LaneObject, MeasureEvent, NoteKind, ParsedBms};

use crate::bms::parser::events::{build_and_resolve_events, RawSlot};
use crate::bms::style::{detect_play_style, PlayStyle};
use std::collections::{HashMap, HashSet};

pub fn parse_bms(text: &str, file_ext: &str, allow_base62: bool) -> Result<ParsedBms, &'static str> {
    let mut header = BmsHeader::default();

    // First pass: detect #BASE 62 and whether 3-digit #WAV/#BMP index mode is present
    let mut declared_base62 = false;
    let mut has_len3_wav = false;
    let mut has_len3_bmp = false;
    let mut appeared_channels = HashSet::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            let upper = trimmed.to_ascii_uppercase();
            let mut words = upper.split_whitespace();
            if allow_base62 && matches!((words.next(), words.next()), (Some("#BASE"), Some("62"))) {
                declared_base62 = true;
            }
            if upper.starts_with("#WAV") || upper.starts_with("#BMP") {
                let rest = &trimmed[4..];
                let idx_len = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).count();
                if idx_len == 3 {
                    if upper.starts_with("#WAV") {
                        has_len3_wav = true;
                    } else {
                        has_len3_bmp = true;
                    }
                }
            }
            // Check data line channels
            if trimmed.len() >= 7 {
                let bytes = trimmed.as_bytes();
                if bytes[6] == b':'
                    && bytes[1].is_ascii_digit()
                    && bytes[2].is_ascii_digit()
                    && bytes[3].is_ascii_digit()
                    && bytes[4].is_ascii_digit()
                    && bytes[5].is_ascii_digit()
                {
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
    let mut raw_channel_data: Vec<(usize, u8, RawSlot)> = Vec::new();
    let mut measure_lengths: HashMap<usize, f64> = HashMap::new();
    let mut max_measure_found: Option<usize> = None;

    for line in text.lines() {
        let trimmed = line.trim_start();
        if !trimmed.starts_with('#') {
            continue;
        }

        let line_content = &trimmed[1..];

        // 1. Data line: #MMMCC:DATA
        if line_content.len() >= 6 && line_content.as_bytes()[5] == b':' {
            let bytes = line_content.as_bytes();
            if bytes[0..5].iter().all(|b| b.is_ascii_digit()) {
                let m_num = match line_content[0..3].parse::<usize>() {
                    Ok(m) => m,
                    Err(_) => continue,
                };
                let ch_str = &line_content[3..5];
                if let Ok(ch_num) = ch_str.parse::<u8>() {
                    max_measure_found = Some(max_measure_found.map_or(m_num, |cur| cur.max(m_num)));

                    // 콜론 뒤에 공백을 둔 줄(#00202: 0.75)도 다른 플레이어처럼 읽는다. 그냥 두면 첫 글자가
                    // 공백이라 아래에서 데이터가 비어, 마디 길이와 노트가 통째로 빠진다.
                    let data_part = line_content[6..].trim_start();
                    // Truncate at trailing whitespace or comment
                    let valid_data: String = data_part
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || (ch_num == 2 && (*c == '.' || *c == '-' || *c == 'e' || *c == 'E' || *c == '+')))
                        .collect();

                    if ch_num == 2 {
                        // Channel 02: measure length multiplier (float, single value)
                        if let Ok(l) = valid_data.parse::<f64>() {
                            if l.is_finite() && l > 0.0 {
                                measure_lengths.insert(m_num, l);
                            }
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

                    // Determine slot width: 2 or 3 (match #WAV/#BMP definition kind separately to prevent misdetection)
                    let is_len3_wav_channel = ch_num == 1 || {
                        let a = ch_num / 10;
                        matches!(a, 1 | 2 | 5 | 6)
                    };
                    let is_len3_bmp_channel = matches!(ch_num, 4 | 6 | 7);
                    let has_matching_len3 = (is_len3_wav_channel && has_len3_wav)
                        || (is_len3_bmp_channel && has_len3_bmp);
                    let has_any_len3 = has_len3_wav || has_len3_bmp;

                    let slot_width = if valid_data.len() % 3 == 0
                        && (has_matching_len3 || (has_any_len3 && valid_data.len() % 2 != 0))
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
        // 선행 공백을 제거한 뒤 명령어 토큰의 바이트 길이로 슬라이싱해 UTF-8 경계 패닉 및 오프셋 오차를 방지한다.
        let trimmed_content = line_content.trim_start();
        let mut words = trimmed_content.split_whitespace();
        let cmd_raw = match words.next() {
            Some(w) => w,
            None => continue,
        };
        let cmd = cmd_raw.to_ascii_uppercase();

        // Note: Spec 02 section 4 & T23:
        // "원본은 숫자형 헤더에서 공백이 2칸이면 무시한다. [원본 특성] #BPM  150 (공백 2칸) -> 무시됨"
        let raw_after_cmd = &trimmed_content[cmd_raw.len()..];
        let has_double_space_after_cmd = raw_after_cmd.starts_with("  ");

        let rest_of_line = raw_after_cmd.trim();

        if cmd == "BPM" && !has_double_space_after_cmd {
            if !bpm_set {
                if let Ok(val) = rest_of_line.parse::<f64>() {
                    if val.is_finite() && val != 0.0 {
                        header.base_bpm = val;
                        bpm_set = true;
                    }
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
                    if tot.is_finite() && tot >= 0.0 {
                        header.total = tot;
                        header.total_specified = true;
                    }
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
                if val.is_finite() && val != 0.0 {
                    header.bpm_table.insert(idx, val);
                }
            }
        } else if cmd.starts_with("STOP") && cmd.len() > 4 {
            let idx = normalize_id(&cmd[4..], header.base62);
            if let Ok(val) = rest_of_line.parse::<f64>() {
                if val.is_finite() && val >= 0.0 {
                    header.stop_table.insert(idx, val);
                }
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

    let events = build_and_resolve_events(
        raw_channel_data,
        play_style,
        header.lnobj.as_ref(),
        &mut measure_lengths,
    );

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
