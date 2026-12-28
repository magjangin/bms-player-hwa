// BMS chart parser

mod compensation;
mod events;
mod types;

pub use types::{BmsHeader, LaneObject, MeasureEvent, NoteKind, ParsedBms};

use crate::bms::parser::events::{build_and_resolve_events, RawSlot};
use crate::bms::style::{detect_play_style, PlayStyle};
use std::collections::{HashMap, HashSet};

/// 번호를 읽기 전에 파일 전체에서 알아야 하는 것
#[derive(Default)]
struct IndexFormat {
    base62: bool,
    /// 세 자리 `#WAV`·`#BMP` 번호를 쓰는지
    wav_len3: bool,
    bmp_len3: bool,
    channels: HashSet<u8>,
}

impl IndexFormat {
    fn detect(text: &str, allow_base62: bool) -> Self {
        let mut found = Self::default();
        for line in text.lines() {
            let trimmed = line.trim();
            if !trimmed.starts_with('#') {
                continue;
            }
            let upper = trimmed.to_ascii_uppercase();
            let mut words = upper.split_whitespace();
            if allow_base62 && matches!((words.next(), words.next()), (Some("#BASE"), Some("62"))) {
                found.base62 = true;
            }
            let is_wav = upper.starts_with("#WAV");
            if is_wav || upper.starts_with("#BMP") {
                let idx_len = trimmed[4..].chars().take_while(|c| c.is_ascii_alphanumeric()).count();
                if idx_len == 3 {
                    if is_wav {
                        found.wav_len3 = true;
                    } else {
                        found.bmp_len3 = true;
                    }
                }
            }
            if let Some((_, channel, _)) = split_data_line(&trimmed[1..]) {
                found.channels.insert(channel);
            }
        }
        found
    }

    /// `#BASE 62`에서만 대소문자가 서로 다른 번호다.
    fn normalize_id(&self, id: &str) -> String {
        if self.base62 {
            id.to_string()
        } else {
            id.to_ascii_uppercase()
        }
    }

    /// 데이터 줄의 번호 자릿수. `#WAV`와 `#BMP`를 따로 봐야 자릿수를 잘못 짚지 않는다.
    fn slot_width(&self, channel: u8, data_len: usize) -> usize {
        let is_wav_channel = channel == 1 || matches!(channel / 10, 1 | 2 | 5 | 6);
        let is_bmp_channel = matches!(channel, 4 | 6 | 7);
        let matching = (is_wav_channel && self.wav_len3) || (is_bmp_channel && self.bmp_len3);
        let any = self.wav_len3 || self.bmp_len3;
        if data_len % 3 == 0 && (matching || (any && data_len % 2 != 0)) {
            3
        } else {
            2
        }
    }
}

/// `MMMCC:DATA`(맨 앞 `#` 제외)를 마디·채널·데이터로 나눈다. 데이터 줄이 아니면 None.
fn split_data_line(content: &str) -> Option<(usize, u8, &str)> {
    let bytes = content.as_bytes();
    if bytes.len() < 6 || bytes[5] != b':' || !bytes[..5].iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some((content[..3].parse().ok()?, content[3..5].parse().ok()?, &content[6..]))
}

/// 01, 03, 04, 06~09, [1-6][1-9]
fn is_recognized_channel(channel: u8) -> bool {
    matches!(channel, 1 | 3 | 4 | 6 | 7 | 8 | 9)
        || ((1..=6).contains(&(channel / 10)) && channel % 10 != 0)
}

/// 데이터 줄에서 모은 것
#[derive(Default)]
struct ChannelData {
    slots: Vec<(usize, u8, RawSlot)>,
    measure_lengths: HashMap<usize, f64>,
    has_lines: bool,
}

impl ChannelData {
    fn add(&mut self, measure: usize, channel: u8, data: &str, format: &IndexFormat) {
        self.has_lines = true;

        // 콜론 뒤에 공백을 둔 줄(#00202: 0.75)도 다른 플레이어처럼 읽는다. 그냥 두면 첫 글자가
        // 공백이라 아래에서 데이터가 비어, 마디 길이와 노트가 통째로 빠진다.
        let data = data.trim_start();
        // 뒤쪽 공백이나 주석에서 끊는다. 남는 글자는 모두 ASCII라 바이트로 잘라도 된다.
        let end = data
            .find(|c: char| !(c.is_ascii_alphanumeric() || (channel == 2 && matches!(c, '.' | '-' | '+'))))
            .unwrap_or(data.len());
        let data = &data[..end];

        if channel == 2 {
            // 마디 길이 배율(값 하나)
            if let Ok(length) = data.parse::<f64>() {
                if length.is_finite() && length > 0.0 {
                    self.measure_lengths.insert(measure, length);
                }
            }
            return;
        }
        if !is_recognized_channel(channel) {
            return;
        }

        let width = format.slot_width(channel, data.len());
        let n = data.len() / width;
        for k in 0..n {
            let id = &data[k * width..(k + 1) * width];
            if id.bytes().all(|b| b == b'0') {
                continue; // 00 or 000 is empty slot
            }
            self.slots.push((measure, channel, RawSlot { k, n, val: format.normalize_id(id) }));
        }
    }
}

/// 값이 하나뿐인 헤더는 처음 나온 것만 쓴다.
struct HeaderReader {
    header: BmsHeader,
    seen: HashSet<&'static str>,
}

impl HeaderReader {
    fn new(base62: bool) -> Self {
        let header = BmsHeader { base62, ..BmsHeader::default() };
        Self { header, seen: HashSet::new() }
    }

    fn text(seen: &mut HashSet<&'static str>, name: &'static str, target: &mut String, value: &str) {
        if seen.insert(name) {
            *target = value.to_string();
        }
    }

    /// 읽을 수 있는 값이 나올 때까지는 다음 줄에 기회를 준다.
    fn number<T: std::str::FromStr>(
        seen: &mut HashSet<&'static str>,
        name: &'static str,
        value: &str,
        is_valid: impl Fn(&T) -> bool,
    ) -> Option<T> {
        if seen.contains(name) {
            return None;
        }
        let parsed = value.parse::<T>().ok().filter(|v| is_valid(v))?;
        seen.insert(name);
        Some(parsed)
    }

    fn read(&mut self, content: &str, format: &IndexFormat) {
        // 선행 공백을 제거한 뒤 명령어 토큰의 바이트 길이로 슬라이싱해 UTF-8 경계 패닉 및 오프셋 오차를 방지한다.
        let content = content.trim_start();
        let Some(cmd_raw) = content.split_whitespace().next() else {
            return;
        };
        let cmd = cmd_raw.to_ascii_uppercase();
        let after_cmd = &content[cmd_raw.len()..];
        let value = after_cmd.trim();
        let (h, seen) = (&mut self.header, &mut self.seen);

        match cmd.as_str() {
            // Note: Spec 02 section 4 & T23:
            // "원본은 숫자형 헤더에서 공백이 2칸이면 무시한다. [원본 특성] #BPM  150 (공백 2칸) -> 무시됨"
            "BPM" => {
                if !after_cmd.starts_with("  ") {
                    if let Some(bpm) = Self::number(seen, "BPM", value, |v: &f64| v.is_finite() && *v != 0.0) {
                        h.base_bpm = bpm;
                    }
                }
            }
            "TITLE" => Self::text(seen, "TITLE", &mut h.title, value),
            "SUBTITLE" => Self::text(seen, "SUBTITLE", &mut h.subtitle, value),
            "ARTIST" => Self::text(seen, "ARTIST", &mut h.artist, value),
            "SUBARTIST" => Self::text(seen, "SUBARTIST", &mut h.subartist, value),
            "GENRE" => Self::text(seen, "GENRE", &mut h.genre, value),
            "STAGEFILE" => Self::text(seen, "STAGEFILE", &mut h.stagefile, value),
            "BACKBMP" => Self::text(seen, "BACKBMP", &mut h.backbmp, value),
            "BANNER" => Self::text(seen, "BANNER", &mut h.banner, value),
            "PLAYLEVEL" => {
                if let Some(level) = Self::number(seen, "PLAYLEVEL", value, |_: &i32| true) {
                    h.play_level = level;
                }
            }
            "RANK" => {
                if let Some(rank) = Self::number(seen, "RANK", value, |_: &i32| true) {
                    h.rank = rank;
                    h.rank_specified = true;
                }
            }
            "TOTAL" => {
                if let Some(total) = Self::number(seen, "TOTAL", value, |v: &f64| v.is_finite() && *v >= 0.0) {
                    h.total = total;
                    h.total_specified = true;
                }
            }
            "DIFFICULTY" => {
                if let Some(difficulty) = Self::number(seen, "DIFFICULTY", value, |_: &i32| true) {
                    h.difficulty = difficulty;
                    h.difficulty_specified = true;
                }
            }
            "LNOBJ" => {
                if seen.insert("LNOBJ") {
                    h.lnobj = Some(format.normalize_id(value));
                }
            }
            _ => Self::read_table_entry(h, &cmd, cmd_raw, value, format),
        }
    }

    /// `#WAVxx`·`#BMPxx`·`#BPMxx`·`#STOPxx`.
    /// 번호는 대문자로 바꾼 `cmd`가 아니라 적힌 그대로(`cmd_raw`)에서 떼야 `#BASE 62`의 `0a`와 `0A`가 갈린다.
    fn read_table_entry(h: &mut BmsHeader, cmd: &str, cmd_raw: &str, value: &str, format: &IndexFormat) {
        let id_after = |name: &str| {
            (cmd.starts_with(name) && cmd.len() > name.len()).then(|| format.normalize_id(&cmd_raw[name.len()..]))
        };
        let number = || value.parse::<f64>().ok().filter(|v| v.is_finite());

        if let Some(id) = id_after("WAV") {
            h.wav_table.insert(id, value.to_string());
        } else if let Some(id) = id_after("BMP") {
            h.bmp_table.insert(id, value.to_string());
        } else if let Some(id) = id_after("BPM") {
            if let Some(bpm) = number().filter(|v| *v != 0.0) {
                h.bpm_table.insert(id, bpm);
            }
        } else if let Some(id) = id_after("STOP") {
            if let Some(stop) = number().filter(|v| *v >= 0.0) {
                h.stop_table.insert(id, stop);
            }
        }
    }
}

pub fn parse_bms(text: &str, file_ext: &str, allow_base62: bool) -> Result<ParsedBms, &'static str> {
    let format = IndexFormat::detect(text, allow_base62);
    let mut headers = HeaderReader::new(format.base62);
    let mut data = ChannelData::default();

    for line in text.lines() {
        let Some(content) = line.trim_start().strip_prefix('#') else {
            continue;
        };
        match split_data_line(content) {
            Some((measure, channel, slots)) => data.add(measure, channel, slots, &format),
            None => headers.read(content, &format),
        }
    }

    if !data.has_lines {
        return Err("No BMS data lines found");
    }

    let header = headers.header;
    let mut measure_lengths = data.measure_lengths;
    // 1P-only player constraint: normalize double styles to 1P equivalents
    let play_style = match detect_play_style(&format.channels, file_ext) {
        PlayStyle::Style10Key => PlayStyle::Style5Key,
        PlayStyle::Style14Key => PlayStyle::Style7Key,
        other => other,
    };

    let events = build_and_resolve_events(
        data.slots,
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
