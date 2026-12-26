pub mod encoding;
pub mod parser;
pub mod preprocessor;
pub mod style;

pub use encoding::*;
pub use parser::*;
pub use preprocessor::*;
pub use style::*;

/// Windows 예약 장치명(CON, PRN, AUX, NUL, CONIN$, CONOUT$, COM1..9, LPT1..9)인지 확인한다.
fn is_windows_reserved_device_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    let upper = base.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "CONIN$"
            | "CONOUT$"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// 차트 헤더(`#WAV`/`#BMP`)에 적힌 상대 에셋 경로가 안전한지 검증한다.
/// 절대경로, 드라이브 프리픽스, 상위 디렉터리 탈출(`..`), NUL 문자,
/// 끝 점/공백 세그먼트, Windows 예약 장치명을 거부한다.
pub fn is_safe_relative_asset_path(raw: &str) -> bool {
    if raw.is_empty() || raw.contains('\0') {
        return false;
    }
    // Windows 드라이브 지정(예: C:foo) 및 UNC/루트 경로 차단
    if raw.starts_with('/') || raw.starts_with('\\') || raw.contains(':') {
        return false;
    }
    let mut has_normal = false;
    for seg in raw.split(['/', '\\']) {
        if seg.is_empty() {
            continue;
        }
        if seg == "." {
            continue;
        }
        if seg == ".." {
            return false;
        }
        if seg.ends_with('.') || seg.ends_with(' ') {
            return false;
        }
        if is_windows_reserved_device_name(seg) {
            return false;
        }
        has_normal = true;
    }
    has_normal
}
