// Encoding detector and decoder for BMS files according to spec/02-bms-format.md

pub fn decode_bms_bytes(bytes: &[u8]) -> Result<String, &'static str> {
    if bytes.is_empty() {
        return Ok(String::new());
    }

    // 1. Check BOM
    if bytes.len() >= 4 {
        if bytes.starts_with(&[0xFF, 0xFE, 0x00, 0x00]) {
            // UTF-32 LE
            let u32_slice: &[u32] = unsafe {
                std::slice::from_raw_parts(
                    bytes[4..].as_ptr() as *const u32,
                    (bytes.len() - 4) / 4,
                )
            };
            return Ok(u32_slice
                .iter()
                .filter_map(|&c| char::from_u32(u32::from_le(c)))
                .collect());
        } else if bytes.starts_with(&[0x00, 0x00, 0xFE, 0xFF]) {
            // UTF-32 BE
            let u32_slice: &[u32] = unsafe {
                std::slice::from_raw_parts(
                    bytes[4..].as_ptr() as *const u32,
                    (bytes.len() - 4) / 4,
                )
            };
            return Ok(u32_slice
                .iter()
                .filter_map(|&c| char::from_u32(u32::from_be(c)))
                .collect());
        }
    }

    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        // UTF-8 BOM
        return String::from_utf8(bytes[3..].to_vec()).map_err(|_| "Invalid UTF-8 after BOM");
    }

    if bytes.starts_with(&[0xFF, 0xFE]) {
        // UTF-16 LE
        let u16_slice: &[u16] = unsafe {
            std::slice::from_raw_parts(
                bytes[2..].as_ptr() as *const u16,
                (bytes.len() - 2) / 2,
            )
        };
        let decoded = char::decode_utf16(u16_slice.iter().map(|&x| u16::from_le(x)))
            .map(|r| r.unwrap_or('\u{FFFD}'))
            .collect();
        return Ok(decoded);
    }

    if bytes.starts_with(&[0xFE, 0xFF]) {
        // UTF-16 BE
        let u16_slice: &[u16] = unsafe {
            std::slice::from_raw_parts(
                bytes[2..].as_ptr() as *const u16,
                (bytes.len() - 2) / 2,
            )
        };
        let decoded = char::decode_utf16(u16_slice.iter().map(|&x| u16::from_be(x)))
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
