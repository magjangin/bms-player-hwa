use bms_player::bms::parser::{parse_bms, NoteKind};
use bms_player::bms::preprocessor::preprocess_bms;
use bms_player::bms::style::{detect_play_style, PlayStyle};
use bms_player::judge::{JudgeGrade, JudgeState, JudgeWindows};
use bms_player::options::{generate_lane_permutation, LaneOption};
use bms_player::timing::create_timeline;
use rand::rngs::mock::StepRng;
use std::collections::HashSet;

#[test]
fn test_t1_basic_timing_and_prepended_measure() {
    let bms_text = "\
#BPM 120
#WAV01 a.wav
#00011:01000100
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    assert_eq!(parsed.play_style, PlayStyle::Style5Key);

    let timeline = create_timeline(&parsed);

    // Notes: 2000 ms (slot 0) and 3000 ms (slot 2)
    let notes: Vec<_> = timeline
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter().map(move |o| (r.time_ms, o)))
        .collect();

    assert_eq!(notes.len(), 2);
    assert!((notes[0].0 - 2000.0).abs() < 1e-4);
    assert!((notes[1].0 - 3000.0).abs() < 1e-4);

    // Measure line 1 at 2000 ms
    let measure_lines: Vec<_> = timeline
        .rows
        .iter()
        .filter(|r| r.is_measure_line)
        .map(|r| (r.measure, r.time_ms))
        .collect();
    assert_eq!(measure_lines.len(), 1);
    assert_eq!(measure_lines[0].0, 1);
    assert!((measure_lines[0].1 - 2000.0).abs() < 1e-4);
}

#[test]
fn test_t2_bpm_change() {
    let bms_text = "\
#BPM 120
#BPM01 240
#00008:0001
#00011:01010101
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);

    let note_times: Vec<f64> = timeline
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter().map(move |_| r.time_ms))
        .collect();

    assert_eq!(note_times.len(), 4);
    assert!((note_times[0] - 2000.0).abs() < 1e-4);
    assert!((note_times[1] - 2500.0).abs() < 1e-4);
    assert!((note_times[2] - 3000.0).abs() < 1e-4);
    assert!((note_times[3] - 3250.0).abs() < 1e-4);

    assert_eq!(timeline.stats.min_bpm, 120.0);
    assert_eq!(timeline.stats.max_bpm, 240.0);
}

#[test]
fn test_t3_stop() {
    let bms_text = "\
#BPM 120
#STOP01 96
#00009:0001
#00011:01010101
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);

    let note_times: Vec<f64> = timeline
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter().map(move |_| r.time_ms))
        .collect();

    assert_eq!(note_times.len(), 4);
    assert!((note_times[0] - 2000.0).abs() < 1e-4);
    assert!((note_times[1] - 2500.0).abs() < 1e-4);
    assert!((note_times[2] - 3000.0).abs() < 1e-4);
    assert!((note_times[3] - 4500.0).abs() < 1e-4);
}

#[test]
fn test_t4_measure_length() {
    let bms_text = "\
#BPM 120
#00002:0.5
#00011:0101
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);

    let note_times: Vec<f64> = timeline
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter().map(move |_| r.time_ms))
        .collect();

    assert_eq!(note_times.len(), 2);
    assert!((note_times[0] - 2000.0).abs() < 1e-4);
    assert!((note_times[1] - 2500.0).abs() < 1e-4);
}

#[test]
fn test_t5_long_notes() {
    // (a) 5x markers
    let bms_a = "\
#BPM 120
#00051:01000100
";
    let parsed_a = parse_bms(bms_a, "bms", true).unwrap();
    let timeline_a = create_timeline(&parsed_a);
    let lns: Vec<_> = timeline_a
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter().map(move |o| (r.time_ms, o.kind)))
        .collect();
    assert_eq!(lns.len(), 2);
    assert_eq!(lns[0].1, NoteKind::LongNoteStart);
    assert!((lns[0].0 - 2000.0).abs() < 1e-4);
    assert_eq!(lns[1].1, NoteKind::LongNoteEnd);
    assert!((lns[1].0 - 3000.0).abs() < 1e-4);

    // (b) #LNOBJ
    let bms_b = "\
#BPM 120
#LNOBJ ZZ
#00011:0100ZZ00
";
    let parsed_b = parse_bms(bms_b, "bms", true).unwrap();
    let timeline_b = create_timeline(&parsed_b);
    let lns_b: Vec<_> = timeline_b
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter().map(move |o| (r.time_ms, o.kind)))
        .collect();
    assert_eq!(lns_b.len(), 2);
    assert_eq!(lns_b[0].1, NoteKind::LongNoteStart);
    assert_eq!(lns_b[1].1, NoteKind::LongNoteEnd);

    // (c) Unpaired marker becomes regular note
    let bms_c = "\
#00051:0100
";
    let parsed_c = parse_bms(bms_c, "bms", true).unwrap();
    let timeline_c = create_timeline(&parsed_c);
    let objs: Vec<_> = timeline_c
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter().map(move |o| o.kind))
        .collect();
    assert_eq!(objs.len(), 1);
    assert_eq!(objs[0], NoteKind::Regular);
}

#[test]
fn test_t6_collision() {
    let bms_text = "\
#BPM 120
#00011:01
#00011:02
#00031:03
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);
    let objs: Vec<_> = timeline
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter().map(move |o| (o.wav_id.clone(), o.kind)))
        .collect();
    // 02 remains, 03 remains
    assert_eq!(objs.len(), 2);
    assert_eq!(objs[0].0, "02");
    assert_eq!(objs[0].1, NoteKind::Regular);
    assert_eq!(objs[1].0, "03");
    assert_eq!(objs[1].1, NoteKind::Invisible);
}

#[test]
fn test_t7_random() {
    let bms_text = "\
#BPM 120
#RANDOM 1
#IF 1
#00011:01
#ENDIF
#IF 2
#00012:01
#ENDIF
";
    let mut rng = StepRng::new(1, 0);
    let preprocessed = preprocess_bms(bms_text, &mut rng);
    let parsed = parse_bms(&preprocessed, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);
    let lanes: Vec<usize> = timeline
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter().map(move |o| o.lane))
        .collect();
    assert_eq!(lanes, vec![1]);
}

#[test]
fn test_t9_no_prepended_measure_when_only_bgm_in_m0() {
    let bms_text = "\
#BPM 120
#00001:01
#00211:01
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);

    // BGM time is 0.0
    let bgm_row = timeline.rows.iter().find(|r| !r.bgm_wavs.is_empty()).unwrap();
    assert!((bgm_row.time_ms - 0.0).abs() < 1e-4);

    // Note time is 4000.0 (measure 2 start)
    let note_row = timeline.rows.iter().find(|r| !r.lane_objects.is_empty()).unwrap();
    assert!((note_row.time_ms - 4000.0).abs() < 1e-4);
}

#[test]
fn test_t10_play_style_detection() {
    let make_set = |arr: &[u8]| arr.iter().copied().collect::<HashSet<u8>>();

    assert_eq!(detect_play_style(&make_set(&[11, 12]), "bms"), PlayStyle::Style5Key);
    assert_eq!(detect_play_style(&make_set(&[11, 12]), "bme"), PlayStyle::Style7Key);
    assert_eq!(detect_play_style(&make_set(&[11, 18]), "bms"), PlayStyle::Style7Key);
    assert_eq!(detect_play_style(&make_set(&[11, 18, 17]), "bme"), PlayStyle::Style9ButtonBme);
    assert_eq!(detect_play_style(&make_set(&[11, 22, 23]), "pms"), PlayStyle::Style9ButtonStandard);
    assert_eq!(detect_play_style(&make_set(&[11, 21, 28]), "bms"), PlayStyle::Style14Key);
    assert_eq!(detect_play_style(&make_set(&[11, 21, 26]), "bms"), PlayStyle::Style10Key);
    assert_eq!(detect_play_style(&make_set(&[11, 15]), "pms"), PlayStyle::Style9ButtonBme);
}

#[test]
fn test_t11_judge_windows() {
    let normal = JudgeWindows::from_rank(2);
    assert_eq!(normal.pgreat, 18.0);
    assert_eq!(normal.great, 40.0);
    assert_eq!(normal.good, 100.0);
    assert_eq!(normal.bad, 200.0);
    assert_eq!(normal.scratch_mult, 1.2);
    assert_eq!(normal.ln_end_mult, 1.5);

    // Scratch multiplier
    assert!((normal.pgreat * normal.get_mult(true, false) - 21.6).abs() < 1e-4);
    assert!((normal.great * normal.get_mult(true, false) - 48.0).abs() < 1e-4);
    assert!((normal.good * normal.get_mult(true, false) - 120.0).abs() < 1e-4);

    // LN End multiplier
    assert!((normal.pgreat * normal.get_mult(false, true) - 27.0).abs() < 1e-4);
    assert!((normal.great * normal.get_mult(false, true) - 60.0).abs() < 1e-4);
    assert!((normal.good * normal.get_mult(false, true) - 150.0).abs() < 1e-4);
}

#[test]
fn test_t12_gauge_floor() {
    let windows = JudgeWindows::from_rank(2);
    // TOTAL 300, N = 600 -> b = 0.5
    let mut state = JudgeState::new(windows, 300.0, 600, 0, true);
    assert_eq!(state.gauge, 20.0);

    state.apply_judge(JudgeGrade::PGreat, 0.0, false);
    assert!((state.gauge - 20.5).abs() < 1e-4);

    state.apply_judge(JudgeGrade::Good, 0.0, false);
    assert!((state.gauge - 20.75).abs() < 1e-4);

    state.apply_judge(JudgeGrade::Bad, 0.0, false);
    assert!((state.gauge - 16.75).abs() < 1e-4);

    state.apply_judge(JudgeGrade::Poor, 0.0, false);
    assert!((state.gauge - 10.75).abs() < 1e-4);

    state.apply_judge(JudgeGrade::EmptyPoor, 0.0, false);
    assert!((state.gauge - 8.75).abs() < 1e-4);

    state.apply_judge(JudgeGrade::Poor, 0.0, false);
    assert!((state.gauge - 2.75).abs() < 1e-4);

    // Floor rule: drops below 2.0 -> clamped to 2.0
    state.apply_judge(JudgeGrade::Poor, 0.0, false);
    assert_eq!(state.gauge, 2.0);

    state.apply_judge(JudgeGrade::Great, 0.0, false);
    assert!((state.gauge - 2.5).abs() < 1e-4);
}

#[test]
fn test_t13_score_and_combo() {
    let windows = JudgeWindows::from_rank(2);
    let mut state = JudgeState::new(windows, 300.0, 20, 0, true);

    for _ in 0..10 {
        state.apply_judge(JudgeGrade::PGreat, 0.0, false);
    }
    for _ in 0..5 {
        state.apply_judge(JudgeGrade::Great, 0.0, false);
    }
    for _ in 0..3 {
        state.apply_judge(JudgeGrade::Good, 0.0, false);
    }
    for _ in 0..2 {
        state.apply_judge(JudgeGrade::Bad, 0.0, false);
    }

    assert_eq!(state.ex_score, 25);
}

#[test]
fn test_t17_mirror_option() {
    let mut rng = StepRng::new(1, 0);
    let mirror_perm = generate_lane_permutation(7, LaneOption::Mirror, &mut rng);
    assert_eq!(mirror_perm, vec![7, 6, 5, 4, 3, 2, 1]);
}

#[test]
fn test_t19_negative_bpm() {
    let bms_text = "\
#BPM 120
#BPM01 -60
#00008:0001
#00011:01010101
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);

    let note_times: Vec<f64> = timeline
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter().map(move |_| r.time_ms))
        .collect();

    assert_eq!(note_times.len(), 4);
    assert!((note_times[0] - 2000.0).abs() < 1e-4);
    assert!((note_times[1] - 2500.0).abs() < 1e-4);
    assert!((note_times[2] - 3000.0).abs() < 1e-4);
    assert!((note_times[3] - 4000.0).abs() < 1e-4);

    assert_eq!(timeline.stats.min_bpm, -60.0);
    assert_eq!(timeline.stats.max_bpm, 120.0);
}

#[test]
fn test_t20_hex_bpm() {
    let bms_text = "\
#BPM 120
#00003:3C
#00011:0101
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);

    let note_times: Vec<f64> = timeline
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter().map(move |_| r.time_ms))
        .collect();

    assert_eq!(note_times.len(), 2);
    assert!((note_times[0] - 2000.0).abs() < 1e-4);
    assert!((note_times[1] - 4000.0).abs() < 1e-4);
}

#[test]
fn test_t21_stop_and_bpm_change_coincident() {
    let bms_text = "\
#BPM 120
#BPM01 240
#STOP01 96
#00008:0001
#00009:0001
#00011:01010101
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);

    let note_times: Vec<f64> = timeline
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter().map(move |_| r.time_ms))
        .collect();

    assert_eq!(note_times.len(), 4);
    assert!((note_times[0] - 2000.0).abs() < 1e-4);
    assert!((note_times[1] - 2500.0).abs() < 1e-4);
    assert!((note_times[2] - 3000.0).abs() < 1e-4);
    assert!((note_times[3] - 3750.0).abs() < 1e-4);
}

#[test]
fn test_t22_unmapped_note_channel_is_bgm() {
    let bms_text = "\
#BPM 120
#00017:01
#00011:02
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    assert_eq!(parsed.play_style, PlayStyle::Style5Key);

    let timeline = create_timeline(&parsed);

    let row = timeline.rows.iter().find(|r| !r.bgm_wavs.is_empty()).unwrap();
    assert_eq!(row.bgm_wavs, vec!["01"]);
}

#[test]
fn test_t23_len3_slot_mode() {
    let bms_text = "\
#BPM 120
#WAV001 a.wav
#00011:001000
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);
    let notes: Vec<_> = timeline
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter().map(move |o| o.wav_id.clone()))
        .collect();
    assert_eq!(notes, vec!["001"]);
}


