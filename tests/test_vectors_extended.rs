use bms_player::bms::parser::{parse_bms, NoteKind};
use bms_player::bms::style::PlayStyle;
use bms_player::judge::{JudgeWindows, PlayEngine, PlayNote};
use bms_player::scroll::{ScrollCalculator, SpeedLockMode};
use bms_player::timing::{create_timeline, scale_timeline_speed, BpmStats, Timeline};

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
fn test_bgm_and_bga_compensation() {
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
