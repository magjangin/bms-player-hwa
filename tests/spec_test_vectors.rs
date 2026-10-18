use bms_player::bms::parser::{parse_bms, NoteKind};
use bms_player::bms::preprocessor::preprocess_bms;
use bms_player::bms::style::{detect_play_style, PlayStyle};
use bms_player::judge::{JudgeGrade, JudgeState, JudgeWindows, PlayEngine, PlayNote};
use bms_player::options::{generate_lane_permutation, LaneOption};
use bms_player::scroll::{ScrollCalculator, SpeedLockMode};
use bms_player::timing::{create_timeline, scale_timeline_speed, BpmStats, Timeline};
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

/// 타임라인의 모든 객체 시각(행 순서)을 모은다
fn note_times(timeline: &Timeline) -> Vec<f64> {
    timeline
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter().map(move |_| r.time_ms))
        .collect()
}

/// main.rs의 PlaySession과 같은 방식으로 타임라인 객체를 PlayNote로 변환한다
fn to_play_notes(timeline: &Timeline) -> Vec<PlayNote> {
    timeline
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter())
        .enumerate()
        .map(|(id, o)| PlayNote {
            id,
            lane: o.lane,
            kind: o.kind,
            time_ms: o.time_ms,
            wav_id: o.wav_id.clone(),
            judged: false,
            paired_end_id: None,
        })
        .collect()
}

#[test]
fn test_t8_index_case_insensitive_without_base62() {
    let bms_text = "\
#BPM 120
#WAV0a a.wav
#00011:0A
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);

    let objs: Vec<_> = timeline.rows.iter().flat_map(|r| r.lane_objects.iter()).collect();
    assert_eq!(objs.len(), 1);

    // 0a와 0A는 같은 번호이므로 노트가 a.wav를 가리킨다
    let resolved = parsed
        .header
        .wav_table
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(&objs[0].wav_id))
        .map(|(_, v)| v.as_str());
    assert_eq!(resolved, Some("a.wav"));
}

#[test]
fn test_t14_note_count_per_ln_mode() {
    let bms_text = "\
#BPM 120
#00011:01010000
#00052:01000100
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);

    // 일반 노트 2 + 롱노트 시작/끝 2 = 4 (신규 모드), 레거시는 끝을 세지 않아 3
    let new_engine = PlayEngine::new(
        to_play_notes(&timeline),
        JudgeWindows::from_rank(parsed.header.rank),
        parsed.header.total,
        0,
        false,
        false,
    );
    let legacy_engine = PlayEngine::new(
        to_play_notes(&timeline),
        JudgeWindows::from_rank(parsed.header.rank),
        parsed.header.total,
        0,
        true,
        false,
    );
    assert_eq!(new_engine.judge.n, 4);
    assert_eq!(legacy_engine.judge.n, 3);
}

#[test]
fn test_t15_music_speed_scaling() {
    let bms_text = "\
#BPM 120
#WAV01 a.wav
#00011:01000100
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);

    // k = 0 이면 시각이 그대로다
    let base = note_times(&scale_timeline_speed(&timeline, 0));
    assert!((base[0] - 2000.0).abs() < 1e-4);
    assert!((base[1] - 3000.0).abs() < 1e-4);

    // k = +12 → s = 2.0: 시각 ÷ 2, BPM × 2
    let fast = scale_timeline_speed(&timeline, 12);
    let fast_times = note_times(&fast);
    assert!((fast_times[0] - 1000.0).abs() < 1e-4);
    assert!((fast_times[1] - 1500.0).abs() < 1e-4);
    assert!((fast.measure_starts[0].bpm - 240.0).abs() < 1e-9);

    // k = −12 → s = 0.5
    let slow_times = note_times(&scale_timeline_speed(&timeline, -12));
    assert!((slow_times[0] - 4000.0).abs() < 1e-4);
    assert!((slow_times[1] - 6000.0).abs() < 1e-4);

    // k = ±1 → s = 2^(1/12) ≈ 1.059463
    let up1 = note_times(&scale_timeline_speed(&timeline, 1));
    assert!((up1[0] - 2000.0 / 2f64.powf(1.0 / 12.0)).abs() < 1e-6);
    let down1 = note_times(&scale_timeline_speed(&timeline, -1));
    assert!((down1[0] - 2000.0 * 2f64.powf(1.0 / 12.0)).abs() < 1e-6);
}

#[test]
fn test_t16_scroll_distance() {
    let stats = BpmStats {
        main_bpm_time: 120.0,
        ..BpmStats::default()
    };
    let mut calc = ScrollCalculator::default(); // H = 1.0, 고정 없음

    // BPM 150, 1000 ms 앞 → 150
    assert_eq!(calc.compute_distance(1000.0, 0.0, &[], 150.0, &stats, None), 150);
    // BPM 120, 고정 없음 → 120
    assert_eq!(calc.compute_distance(1000.0, 0.0, &[], 120.0, &stats, None), 120);

    // 메인 시간(120) 고정: F = 150/120 = 1.25 → 150
    calc.lock_mode = SpeedLockMode::MainTime;
    assert_eq!(calc.compute_distance(1000.0, 0.0, &[], 120.0, &stats, None), 150);

    // 레귤러 스피드: BPM과 무관하게 150, H = 2.0 → 300
    calc.lock_mode = SpeedLockMode::RegularSpeed;
    assert_eq!(calc.compute_distance(1000.0, 0.0, &[], 120.0, &stats, None), 150);
    calc.high_speed = 2.0;
    assert_eq!(calc.compute_distance(1000.0, 0.0, &[], 120.0, &stats, None), 300);
}

#[test]
fn test_t18_long_note_across_measures_start_info() {
    let bms_text = "\
#BPM 120
#00051:01
#00251:01
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);

    let objs: Vec<_> = timeline.rows.iter().flat_map(|r| r.lane_objects.iter()).collect();
    let start = objs.iter().find(|o| o.kind == NoteKind::LongNoteStart).unwrap();
    let end = objs.iter().find(|o| o.kind == NoteKind::LongNoteEnd).unwrap();
    assert!((start.time_ms - 2000.0).abs() < 1e-4);
    assert!((end.time_ms - 6000.0).abs() < 1e-4);

    let at = |m: usize| timeline.measure_starts.iter().find(|s| s.measure == m).unwrap();

    // 2마디(4000 ms)에서 재시작: 시작은 지났고 끝은 아직 → 레인이 눌린 상태
    assert!((at(2).time_ms - 4000.0).abs() < 1e-4);
    assert_eq!(at(2).holding_lanes, vec![start.lane]);

    // 3마디(6000 ms)는 끝과 같은 시각 → 눌린 레인 없음
    assert!((at(3).time_ms - 6000.0).abs() < 1e-4);
    assert!(at(3).holding_lanes.is_empty());
}

#[test]
fn test_t24_long_note_overrides_regular_at_same_position() {
    let bms_text = "\
#BPM 120
#00011:01
#00051:01000100
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);

    // 같은 레인·위치의 일반 노트는 사라지고 롱노트 시작/끝만 남는다
    let objs: Vec<_> = timeline.rows.iter().flat_map(|r| r.lane_objects.iter()).collect();
    assert_eq!(objs.len(), 2);
    assert_eq!(objs[0].kind, NoteKind::LongNoteStart);
    assert_eq!(objs[1].kind, NoteKind::LongNoteEnd);
}

#[test]
fn test_t24_lnobj_skipped_after_invisible_note() {
    let bms_text = "\
#BPM 120
#LNOBJ ZZ
#00031:0100
#00011:00ZZ
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    let timeline = create_timeline(&parsed);

    // ZZ 바로 앞 객체가 투명 노트이므로 롱노트 끝으로 바꾸지 않는다
    let zz = timeline
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter())
        .find(|o| o.wav_id.eq_ignore_ascii_case("ZZ"))
        .unwrap();
    assert_eq!(zz.kind, NoteKind::Regular);
    // 0마디는 투명 노트 때문에 선행 마디가 붙는다 → 틱 96 = 2000 + 1000
    assert!((zz.time_ms - 3000.0).abs() < 1e-4);
}

#[test]
fn test_spec_09_bgm_and_bga_compensation() {
    let bms_text = "\
#BPM 120
#WAV01 kick.wav
#WAV10 music.ogg
#BMP01 video.mp4
#00011:0101
";
    let mut parsed = parse_bms(bms_text, "bms", true).unwrap();
    assert!(parsed.events.iter().all(|e| e.bgm_wavs.is_empty()));
    assert!(parsed.events.iter().all(|e| e.bga_base.is_none()));

    // 보정 적용: 키음 01을 제외한 10(music.ogg)이 BGM으로, BMP01(video.mp4)이 BGA로 0마디에 주입되어야 함
    parsed.apply_compensations(None);

    let m0 = parsed.events.iter().find(|e| e.measure == 0 && e.fraction == (0, 1)).unwrap();
    assert_eq!(m0.bgm_wavs, vec!["10"]);
    assert_eq!(m0.bga_base, Some("01".to_string()));
}

#[test]
fn test_1p_only_enforcement() {
    // A chart with both 1P channels (11, 18) and 2P channel (21)
    let bms_text = "\
#BPM 120
#WAV01 kick.wav
#WAV10 bgm.ogg
#00021:10
#00111:01
#00118:01
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    // Must be normalized to 1P 7Key
    assert_eq!(parsed.play_style, PlayStyle::Style7Key);
    assert!(!parsed.play_style.is_double());
    assert_eq!(parsed.play_style.active_lanes(), vec![0, 1, 2, 3, 4, 5, 6, 7]);

    let timeline = create_timeline(&parsed);
    // 2P channel 21 is treated as BGM
    let bgm_present = timeline.rows.iter().any(|r| r.bgm_wavs.contains(&"10".to_string()));
    assert!(bgm_present);

    // No lane object in lane >= 10
    let any_2p_note = timeline
        .rows
        .iter()
        .flat_map(|r| r.lane_objects.iter())
        .any(|o| o.lane >= 10);
    assert!(!any_2p_note);
}


