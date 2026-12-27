// Encoding detector and decoder for BMS files

pub fn decode_bms_bytes(bytes: &[u8]) -> Result<String, &'static str> {
    if bytes.is_empty() {
        return Ok(String::new());
    }

    // 1. Check BOM
    if bytes.len() >= 4 {
        if bytes.starts_with(&[0xFF, 0xFE, 0x00, 0x00]) {
            // UTF-32 LE
            return Ok(bytes[4..]
                .as_chunks::<4>()
                .0
                .iter()
                .filter_map(|&c| char::from_u32(u32::from_le_bytes(c)))
                .collect());
        } else if bytes.starts_with(&[0x00, 0x00, 0xFE, 0xFF]) {
            // UTF-32 BE
            return Ok(bytes[4..]
                .as_chunks::<4>()
                .0
                .iter()
                .filter_map(|&c| char::from_u32(u32::from_be_bytes(c)))
                .collect());
        }
    }

    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        // UTF-8 BOM (fall back to lossy decoding if a stray invalid byte exists)
        return match String::from_utf8(bytes[3..].to_vec()) {
            Ok(s) => Ok(s),
            Err(e) => {
                eprintln!("[BMS] Warning: invalid UTF-8 byte after BOM, using lossy decode: {}", e.utf8_error());
                Ok(String::from_utf8_lossy(e.as_bytes()).into_owned())
            }
        };
    }

    if bytes.starts_with(&[0xFF, 0xFE]) {
        // UTF-16 LE
        let decoded = char::decode_utf16(
            bytes[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&c| u16::from_le_bytes(c)),
        )
        .map(|r| r.unwrap_or('\u{FFFD}'))
        .collect();
        return Ok(decoded);
    }

    if bytes.starts_with(&[0xFE, 0xFF]) {
        // UTF-16 BE
        let decoded = char::decode_utf16(
            bytes[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&c| u16::from_be_bytes(c)),
        )
        .map(|r| r.unwrap_or('\u{FFFD}'))
        .collect();
        return Ok(decoded);
    }

    // 2. Check if first 64 KiB is strict UTF-8 (allowing incomplete trailing sequence)
    let check_len = bytes.len().min(64 * 1024);
    let sample = &bytes[..check_len];

    let mut is_utf8 = false;
    match std::str::from_utf8(sample) {
        Ok(_) => {
            is_utf8 = true;
        }
        Err(e) => {
            // Allow incomplete trailing multi-byte sequence if error is at end of 64 KiB boundary
            if e.error_len().is_none() && check_len < bytes.len() {
                // Incomplete sequence at boundary
                is_utf8 = true;
            }
        }
    }

    if is_utf8 {
        if let Ok(s) = std::str::from_utf8(bytes) {
            return Ok(s.to_string());
        }
    }

    // 3. A UTF-8 file with only a few broken bytes: keep the readable text
    if looks_like_damaged_utf8(bytes) {
        return Ok(String::from_utf8_lossy(bytes).into_owned());
    }

    // 4. Shift_JIS (CP932) or Korean (CP949). Each decodes most of the other's bytes without an
    //    error, so pick the one with fewer characters that are rare in its language.
    let korean_first = odd_ratio_as_cp949(bytes) < odd_ratio_as_shift_jis(bytes);
    let (first, second) = if korean_first {
        (encoding_rs::EUC_KR, encoding_rs::SHIFT_JIS)
    } else {
        (encoding_rs::SHIFT_JIS, encoding_rs::EUC_KR)
    };
    let (text, _, had_errors) = first.decode(bytes);
    if had_errors {
        let (other, _, other_errors) = second.decode(bytes);
        if !other_errors {
            return Ok(other.into_owned());
        }
    }
    Ok(text.into_owned())
}

/// True when over 3/4 of the non-ASCII bytes form valid UTF-8 sequences of 3+ bytes (Hangul, kana, kanji).
fn looks_like_damaged_utf8(bytes: &[u8]) -> bool {
    if odd_ratio_as_cp949(bytes) == 0.0 {
        return false; // every character is common Hangul: Korean
    }
    let (mut total, mut valid, mut i) = (0usize, 0usize, 0usize);
    while i < bytes.len() {
        let len = match bytes[i] {
            0x00..=0x7F => {
                i += 1;
                continue;
            }
            0xC2..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF4 => 4,
            _ => 1,
        };
        let mut matched = 1;
        while matched < len && bytes.get(i + matched).is_some_and(|b| b & 0xC0 == 0x80) {
            matched += 1;
        }
        total += matched;
        if len > 2 && matched == len {
            valid += len;
        }
        i += matched;
    }
    valid * 4 > total * 3
}

/// Share of half-width katakana when read as Shift_JIS. One Hangul syllable turns into two of them.
fn odd_ratio_as_shift_jis(bytes: &[u8]) -> f64 {
    odd_ratio(bytes, |b, _| (0xA1..=0xDF).contains(&b), |b| !(0xA1..=0xDF).contains(&b))
}

/// Share of extended (rare) Hangul when read as CP949. Shift_JIS kana and kanji mostly land there.
fn odd_ratio_as_cp949(bytes: &[u8]) -> f64 {
    odd_ratio(bytes, |b, next| b < 0xA1 || next.is_some_and(|n| n < 0xA1), |_| true)
}

fn odd_ratio(bytes: &[u8], odd: impl Fn(u8, Option<u8>) -> bool, two_bytes: impl Fn(u8) -> bool) -> f64 {
    let (mut total, mut count, mut i) = (0u32, 0u32, 0usize);
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            total += 1;
            count += u32::from(odd(b, bytes.get(i + 1).copied()));
            i += usize::from(two_bytes(b));
        }
        i += 1;
    }
    if total == 0 { 0.0 } else { f64::from(count) / f64::from(total) }
}

pub fn is_bms_file(bytes: &[u8]) -> bool {
    let check_len = bytes.len().min(4096);
    let sample = &bytes[..check_len];
    let text = match decode_bms_bytes(sample) {
        Ok(t) => t,
        Err(_) => return false,
    };

    let prefixes = [
        "#TITLE", "#GENRE", "#ARTIST", "#BPM", "#PLAYER", "#RANK", "#WAV",
        "#STAGEFILE", "#BACKBMP", "#BANNER", "#LNOBJ", "#DIFFICULTY", "#TOTAL",
    ];

    for line in text.lines() {
        let trimmed = line.trim_start();
        let upper = trimmed.to_ascii_uppercase();
        for &p in &prefixes {
            if upper.starts_with(p) {
                return true;
            }
        }
        // Check data line `#` + 3 digits + 2 chars + `:`
        if trimmed.starts_with('#') && trimmed.len() >= 7 {
            let bytes = trimmed.as_bytes();
            if bytes[1].is_ascii_digit()
                && bytes[2].is_ascii_digit()
                && bytes[3].is_ascii_digit()
                && bytes[6] == b':'
            {
                return true;
            }
        }
    }

    false
}
