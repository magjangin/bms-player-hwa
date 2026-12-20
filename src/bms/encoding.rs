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

    // 3. Fallback: Shift_JIS (CP932)
    let (cow, _, had_errors) = encoding_rs::SHIFT_JIS.decode(bytes);
    if !had_errors {
        return Ok(cow.into_owned());
    }

    // If Shift_JIS had errors, try UTF-8 with lossy replacement or Shift_JIS with replacement
    Ok(cow.into_owned())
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
