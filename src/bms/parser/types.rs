use crate::bms::style::PlayStyle;
use std::collections::HashMap;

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
