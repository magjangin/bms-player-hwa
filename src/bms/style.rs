// BMS PlayStyle detection and channel-to-lane mapping per spec/04-lane-layouts.md

use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayStyle {
    Style5Key,
    Style7Key,
    Style10Key,
    Style14Key,
    Style9ButtonStandard,
    Style9ButtonBme,
}

impl PlayStyle {
    pub fn is_double(&self) -> bool {
        // Enforce 1P-only player: never double play
        false
    }

    pub fn key_count(&self) -> usize {
        match self {
            PlayStyle::Style5Key | PlayStyle::Style10Key => 5,
            PlayStyle::Style7Key | PlayStyle::Style14Key => 7,
            PlayStyle::Style9ButtonStandard | PlayStyle::Style9ButtonBme => 9,
        }
    }

    pub fn active_lanes(&self) -> Vec<usize> {
        match self {
            PlayStyle::Style5Key | PlayStyle::Style10Key => vec![0, 1, 2, 3, 4, 5],
            PlayStyle::Style7Key | PlayStyle::Style14Key => vec![0, 1, 2, 3, 4, 5, 6, 7],
            PlayStyle::Style9ButtonStandard | PlayStyle::Style9ButtonBme => {
                vec![1, 2, 3, 4, 5, 6, 7, 8, 9]
            }
        }
    }
}

pub fn detect_play_style(appeared_channels: &HashSet<u8>, file_extension: &str) -> PlayStyle {
    let ext = file_extension.to_ascii_lowercase();

    // D = {21..29, 41..49, 61..69}
    let d_family = |c: u8| {
        (21..=29).contains(&c) || (41..=49).contains(&c) || (61..=69).contains(&c)
    };
    let has_d = appeared_channels.iter().any(|&c| d_family(c));

    let k14 = [18, 19, 28, 29, 38, 39, 48, 49, 58, 59, 68, 69];
    let k10 = [16, 21, 26, 36, 41, 46, 56, 61, 66];
    let k7 = [18, 19, 38, 39, 58, 59];
    let pms = [17, 37, 57];

    if has_d {
        if appeared_channels.iter().any(|c| k14.contains(c)) {
            PlayStyle::Style14Key
        } else if appeared_channels.iter().any(|c| k10.contains(c)) {
            PlayStyle::Style10Key
        } else {
            PlayStyle::Style9ButtonStandard
        }
    } else if appeared_channels.iter().any(|c| k7.contains(c)) {
        if appeared_channels.iter().any(|c| pms.contains(c)) {
            PlayStyle::Style9ButtonBme
        } else {
            PlayStyle::Style7Key
        }
    } else if ext == "pms" {
        PlayStyle::Style9ButtonBme
    } else if ext == "bme" || ext == "bml" {
        PlayStyle::Style7Key
    } else {
        PlayStyle::Style5Key
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelNoteKind {
    VisibleNote,
    InvisibleNote,
    LongNoteMarker,
}

pub struct LaneMappingResult {
    pub lane: usize,
    pub kind: ChannelNoteKind,
}

/// Maps channel number (e.g. 11..69) to target lane (0..19) and NoteKind.
/// Returns None if channel is unmapped for the current style (which should then be treated as BGM).
pub fn map_channel_to_lane(style: PlayStyle, channel: u8) -> Option<LaneMappingResult> {
    let a = channel / 10;
    let b = channel % 10;
    if !(1..=6).contains(&a) || !(1..=9).contains(&b) {
        return None;
    }

    let kind = match a {
        1 | 2 => ChannelNoteKind::VisibleNote,
        3 | 4 => ChannelNoteKind::InvisibleNote,
        5 | 6 => ChannelNoteKind::LongNoteMarker,
        _ => return None,
    };

    let is_2p_channel = matches!(a, 2 | 4 | 6);

    match style {
        PlayStyle::Style5Key => {
            if is_2p_channel {
                return None;
            }
            let lane = match b {
                1..=5 => b as usize,
                6 => 0,
                _ => return None,
            };
            Some(LaneMappingResult { lane, kind })
        }
        PlayStyle::Style7Key => {
            if is_2p_channel {
                return None;
            }
            let lane = match b {
                1..=5 => b as usize,
                6 => 0,
                8 => 6,
                9 => 7,
                _ => return None,
            };
            Some(LaneMappingResult { lane, kind })
        }
        PlayStyle::Style10Key => {
            if is_2p_channel {
                return None;
            }
            let lane = match b {
                1..=5 => b as usize,
                6 => 0,
                _ => return None,
            };
            Some(LaneMappingResult { lane, kind })
        }
        PlayStyle::Style14Key => {
            if is_2p_channel {
                return None;
            }
            let lane = match b {
                1..=5 => b as usize,
                6 => 0,
                8 => 6,
                9 => 7,
                _ => return None,
            };
            Some(LaneMappingResult { lane, kind })
        }
        PlayStyle::Style9ButtonStandard => {
            if !is_2p_channel {
                // 1P: 1..5 -> lanes 1..5
                if (1..=5).contains(&b) {
                    Some(LaneMappingResult { lane: b as usize, kind })
                } else {
                    None
                }
            } else {
                // 2P: 2..5 -> lanes 6..9
                if (2..=5).contains(&b) {
                    Some(LaneMappingResult {
                        lane: (b + 4) as usize,
                        kind,
                    })
                } else {
                    None
                }
            }
        }
        PlayStyle::Style9ButtonBme => {
            if is_2p_channel {
                return None;
            }
            let lane = match b {
                1..=5 => b as usize,
                8 => 6,
                9 => 7,
                6 => 8,
                7 => 9,
                _ => return None,
            };
            Some(LaneMappingResult { lane, kind })
        }
    }
}
