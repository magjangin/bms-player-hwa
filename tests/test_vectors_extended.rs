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

// 맥이 USB·네트워크 폴더에 남기는 부속 파일(._음악.mp4)은 이름순 맨 앞이라 진짜 영상 대신 골라졌다.
#[test]
fn test_auto_bga_skips_mac_sidecar_files() {
    let dir = std::env::temp_dir().join(format!("bms_player_mac_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("._clip.mp4"), b"x").unwrap();
    let auto = |dir: &std::path::Path| {
        let mut parsed = parse_bms("#BPM 120\n#WAV01 kick.wav\n#00011:0101\n", "bms", true).unwrap();
        parsed.apply_compensations(Some(dir));
        parsed.header.bmp_table.get("__AUTO_BGA__").cloned()
    };
    let only_sidecar = auto(&dir);
    std::fs::write(dir.join("clip.mp4"), b"x").unwrap();
    let with_real = auto(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(only_sidecar, None);
    assert_eq!(with_real, Some("clip.mp4".to_string()));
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

#[test]
fn test_utf16_and_utf32_bom_decode_unaligned() {
    use bms_player::bms::encoding::decode_bms_bytes;

    let sample = "#TITLE OK\n";

    let mut utf16_le = vec![0xAA, 0xFF, 0xFE];
    for u in sample.encode_utf16() {
        utf16_le.extend_from_slice(&u.to_le_bytes());
    }
    assert_eq!(decode_bms_bytes(&utf16_le[1..]).unwrap(), sample);

    let mut utf16_be = vec![0xAA, 0xFE, 0xFF];
    for u in sample.encode_utf16() {
        utf16_be.extend_from_slice(&u.to_be_bytes());
    }
    utf16_be.push(0x00); // truncated trailing byte must be ignored safely
    assert_eq!(decode_bms_bytes(&utf16_be[1..]).unwrap(), sample);

    let mut utf32_le = vec![0xAA, 0xFF, 0xFE, 0x00, 0x00];
    for c in sample.chars() {
        utf32_le.extend_from_slice(&(c as u32).to_le_bytes());
    }
    assert_eq!(decode_bms_bytes(&utf32_le[1..]).unwrap(), sample);

    let mut utf32_be = vec![0xAA, 0x00, 0x00, 0xFE, 0xFF];
    for c in sample.chars() {
        utf32_be.extend_from_slice(&(c as u32).to_be_bytes());
    }
    utf32_be.push(0x00); // truncated trailing byte must be ignored safely
    assert_eq!(decode_bms_bytes(&utf32_be[1..]).unwrap(), sample);

    // UTF-8 BOM with invalid trailing byte falls back to lossy string
    let bad_utf8_bom = [0xEF, 0xBB, 0xBF, b'#', b'A', 0xFF, b'B'];
    let decoded = decode_bms_bytes(&bad_utf8_bom).unwrap();
    assert!(decoded.starts_with("#A"));
    assert!(decoded.ends_with('B'));
}

#[test]
fn test_nested_random_and_invalid_elseif() {
    use bms_player::bms::preprocessor::preprocess_bms;
    use rand::rngs::mock::StepRng;

    let script = "\
#RANDOM 1
#IF 1
#RANDOM 1
#IF 1
INNER_OK
#ENDIF
#IF 2
INNER_SKIP
#ENDIF
OUTER_STILL_1
#ENDIF
#IF 2
OUTER_SKIP
#ENDIF
#RANDOM 0
#IF 1
BAD_IF
#ELSEIF abc
BAD_ELSEIF
#ENDIF
";
    let mut rng = StepRng::new(1, 0);
    let out = preprocess_bms(script, &mut rng);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines, vec!["INNER_OK", "OUTER_STILL_1"]);
}

#[test]
fn test_malformed_numeric_headers_guarded() {
    let bms_text = "\
#BPM 0
#BPM NaN
#TOTAL NaN
#BPM01 0
#BPM02 inf
#STOP01 -10
#00002:-1.0
#00002:NaN
#00008:0102
#00009:01
#00011:0101
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    assert!(parsed.header.base_bpm.is_finite() && parsed.header.base_bpm != 0.0);
    assert!(parsed.header.total.is_finite() && parsed.header.total >= 0.0);
    assert_eq!(parsed.measure_lengths.get(&0), Some(&1.0));
    assert!(!parsed.measure_lengths.contains_key(&1));
    assert!(parsed.header.bpm_table.is_empty());
    assert!(parsed.header.stop_table.is_empty());

    let timeline = create_timeline(&parsed);
    assert!(timeline.total_length_ms.is_finite());
    for row in &timeline.rows {
        assert!(row.time_ms.is_finite());
    }
}

#[test]
fn test_odd_even_small_lane_counts_terminate() {
    use bms_player::options::{generate_lane_permutation, LaneOption};
    use rand::rngs::mock::StepRng;

    let mut rng = StepRng::new(1, 1);
    for n in 0..=5 {
        let perm = generate_lane_permutation(n, LaneOption::OddEven, &mut rng);
        assert_eq!(perm.len(), n);
    }
}

#[test]
fn test_scroll_distance_across_bpm_and_stop() {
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
    let calc = ScrollCalculator::default();
    // Before measure 1 (2000ms) up to 3750ms (includes BPM change 120->240 and 500ms STOP)
    let d_before = calc.compute_distance(3750.0, 2000.0, &timeline.rows, 120.0, &timeline.stats, None);
    let d_past = calc.compute_distance(1500.0, 2500.0, &timeline.rows, 120.0, &timeline.stats, None);
    // Current scroll model applies row.stop_ms with pre-change bpm_during (120):
    // 2000..3000 (+120) - stop(60) + 3000..3750 at 240bpm (+180) = 240
    assert_eq!(d_before, 240);
    // Past target at 1500 while now=2500 (still 120bpm) => -120
    assert_eq!(d_past, -120);
}

#[test]
fn test_len3_wav_and_bmp_scoped_separately() {
    // 3-digit #BMP must parse even-length BGA channel 04 as 3-digit slots without corrupting 2-digit WAV notes
    let bms_bmp3_wav2 = "\
#BPM 120
#WAV01 kick.wav
#WAV02 snare.wav
#WAV03 hat.wav
#BMP001 bg.png
#00004:001000
#00111:010203
";
    let parsed1 = parse_bms(bms_bmp3_wav2, "bms", true).unwrap();
    let bga_ids: Vec<_> = parsed1
        .events
        .iter()
        .filter_map(|e| e.bga_base.as_deref())
        .collect();
    assert_eq!(bga_ids, vec!["001"]);
    let note_ids1: Vec<_> = parsed1
        .events
        .iter()
        .flat_map(|e| e.lane_objects.iter().map(|o| o.wav_id.as_str()))
        .collect();
    assert_eq!(note_ids1, vec!["01", "02", "03"]);

    // 3-digit #WAV must NOT turn an even-length 2-digit BGA channel 04 into 3-digit slots
    let bms_wav3_bmp2 = "\
#BPM 120
#WAV001 kick.wav
#BMP01 a.png
#BMP02 b.png
#BMP03 c.png
#00004:010203
#00111:001000
";
    let parsed2 = parse_bms(bms_wav3_bmp2, "bms", true).unwrap();
    let bga_ids2: Vec<_> = parsed2
        .events
        .iter()
        .filter_map(|e| e.bga_base.as_deref())
        .collect();
    assert_eq!(bga_ids2, vec!["01", "02", "03"]);
    let note_ids2: Vec<_> = parsed2
        .events
        .iter()
        .flat_map(|e| e.lane_objects.iter().map(|o| o.wav_id.as_str()))
        .collect();
    assert_eq!(note_ids2, vec!["001"]);
}

#[test]
fn test_header_leading_space_and_utf8_command_no_panic() {
    // 선행 공백 헤더 및 멀티바이트 UTF-8 명령어에서 슬라이싱 패닉/오프셋 오류가 없어야 한다.
    // 이중 공백 숫자 헤더(#BPM  150) 무시 규칙은 그대로 유지되어야 한다.
    let bms_text = "\
#   TITLE   HELLO
#한글제목 테스트
#BPM  150
#BPM 140
#00011:01
";
    let parsed = parse_bms(bms_text, "bms", true).unwrap();
    assert_eq!(parsed.header.title, "HELLO");
    assert_eq!(parsed.header.base_bpm, 140.0);
}

#[test]
fn test_safe_relative_asset_path_guards_windows_reserved_and_traversal() {
    use bms_player::bms::is_safe_relative_asset_path;

    // 안전한 상대 경로
    assert!(is_safe_relative_asset_path("kick.wav"));
    assert!(is_safe_relative_asset_path("sub/kick_01.ogg"));
    assert!(is_safe_relative_asset_path("keys\\01.flac"));
    assert!(is_safe_relative_asset_path("./bgm.mp3"));
    assert!(is_safe_relative_asset_path("console.wav"));

    // 거부되어야 할 위험 경로
    assert!(!is_safe_relative_asset_path(""));
    assert!(!is_safe_relative_asset_path("CON"));
    assert!(!is_safe_relative_asset_path("con.wav"));
    assert!(!is_safe_relative_asset_path("PRN.ogg"));
    assert!(!is_safe_relative_asset_path("AUX"));
    assert!(!is_safe_relative_asset_path("NUL.mp4"));
    assert!(!is_safe_relative_asset_path("CONIN$"));
    assert!(!is_safe_relative_asset_path("CONOUT$.wav"));
    assert!(!is_safe_relative_asset_path("COM1.wav"));
    assert!(!is_safe_relative_asset_path("LPT9.png"));
    assert!(!is_safe_relative_asset_path("../secret.wav"));
    assert!(!is_safe_relative_asset_path("sub/../../secret.wav"));
    assert!(!is_safe_relative_asset_path("C:\\Windows\\System32\\cmd.exe"));
    assert!(!is_safe_relative_asset_path("/etc/passwd"));
    assert!(!is_safe_relative_asset_path("\\\\server\\share\\a.wav"));
    assert!(!is_safe_relative_asset_path("kick.wav."));
    assert!(!is_safe_relative_asset_path("kick.wav "));
    assert!(!is_safe_relative_asset_path("dir /kick.wav"));
    assert!(!is_safe_relative_asset_path("a\0b.wav"));
}

#[test]
fn test_canvas_and_math_non_finite_and_overflow_guards() {
    use bms_player::judge::{JudgeState, JudgeWindows};
    use bms_player::render::canvas::{Canvas, Color};

    let c1 = Color::rgb(10, 20, 30);
    let c2 = Color::rgb(200, 210, 220);
    assert_eq!(c1.lerp(c2, f32::NAN), c1);
    assert_eq!(c1.lerp(c2, f32::INFINITY), c1);
    assert_eq!(c1.lerp(c2, f32::NEG_INFINITY), c1);

    let mut canvas = Canvas::new(16, 16);
    // i32::MAX 경계 연산 오버플로우 없이 안전하게 클리핑되어야 한다.
    canvas.fill_rect(10, 10, i32::MAX, i32::MAX, c2);
    canvas.fill_rect_additive(10, 10, i32::MAX, i32::MAX, Color::rgba(5, 5, 5, 255));
    canvas.blit_rgba(10, 10, usize::MAX, 4, &[0u8; 16]);
    canvas.draw_circle_additive(i32::MAX, i32::MIN, 5, c1, c2);

    let stats = BpmStats {
        main_bpm_time: f64::INFINITY,
        ..BpmStats::default()
    };
    let calc = ScrollCalculator {
        high_speed: f64::NAN,
        lock_mode: SpeedLockMode::MainTime,
        ..Default::default()
    };
    assert_eq!(calc.compute_distance(f64::NAN, 0.0, &[], 120.0, &stats, None), 0);
    assert_eq!(calc.compute_distance(1000.0, f64::INFINITY, &[], 120.0, &stats, None), 0);
    assert!(calc.lock_mode.factor(&stats).is_finite());

    let judge = JudgeState::new(JudgeWindows::from_rank(2), f64::NAN, 10, 0, true);
    assert!(judge.total.is_finite() && judge.total >= 0.0);
}

#[test]
fn test_korean_japanese_and_damaged_utf8_decode() {
    use bms_player::bms::encoding::decode_bms_bytes;

    for title in ["벚꽃 엔딩", "가", "남자를 몰라"] {
        let line = format!("#TITLE {title}\r\n");
        assert_eq!(decode_bms_bytes(&encoding_rs::EUC_KR.encode(&line).0).unwrap(), line);
    }
    for title in ["千本桜", "アイドル", "うっせぇわ", "あ"] {
        let line = format!("#TITLE {title}\r\n");
        assert_eq!(decode_bms_bytes(&encoding_rs::SHIFT_JIS.encode(&line).0).unwrap(), line);
    }

    let mut damaged = "#TITLE 벚꽃 엔딩\r\n#ARTIST 아이유".as_bytes().to_vec();
    damaged.pop();
    assert!(decode_bms_bytes(&damaged).unwrap().starts_with("#TITLE 벚꽃 엔딩\r\n#ARTIST 아이"));
}

/// `#SETRANDOM n` 은 난수 대신 정해 둔 값을 쓴다. 모르는 명령으로 넘기면 갈래가 모두 사라졌다
#[test]
fn test_setrandom_uses_fixed_value() {
    use bms_player::bms::preprocessor::preprocess_bms;
    use rand::rngs::mock::StepRng;

    let script = "#SETRANDOM 2\n#IF 1\nONE\n#ENDIF\n#IF 2\nTWO\n#ENDIF\n#ENDRANDOM\nAFTER\n";
    let out = preprocess_bms(script, &mut StepRng::new(0, 1));
    assert_eq!(out.lines().collect::<Vec<_>>(), vec!["TWO", "AFTER"]);

    // 값이 없으면 어느 갈래도 고르지 않는다
    let out = preprocess_bms("#SETRANDOM\n#IF 1\nONE\n#ENDIF\nAFTER\n", &mut StepRng::new(0, 1));
    assert_eq!(out.lines().collect::<Vec<_>>(), vec!["AFTER"]);
}

/// 콜론 뒤에 공백을 둔 줄도 읽는다. 예전에는 마디 길이와 노트가 통째로 빠졌다
#[test]
fn test_space_after_colon_is_accepted() {
    let spaced = parse_bms("#BPM 120\n#WAV01 a.wav\n#00102: 0.5 \n#00211: 0001\n", "bms", true).unwrap();
    let plain = parse_bms("#BPM 120\n#WAV01 a.wav\n#00102:0.5\n#00211:0001\n", "bms", true).unwrap();
    let times = note_times(&create_timeline(&spaced));
    assert_eq!(times.len(), 1);
    assert_eq!(times, note_times(&create_timeline(&plain)));
}

#[test]
fn test_base62_indices_keep_their_case() {
    // 번호를 대문자로 바꿔 등록해서 0a 노트는 소리를 못 찾고 0A 와 겹치면 뒤의 것이 이기던 문제
    let bms_text = "#BPM 120\n#BASE 62\n#LNOBJ zZ\n#WAV0a lower.wav\n#WAV0A upper.wav\n#BMP0b lower.png\n#BMP0B upper.png\n#BPM0c 150\n#BPM0C 180\n#STOP0d 48\n#STOP0D 96\n#00111:0a0A\n";
    let header = parse_bms(bms_text, "bms", true).unwrap().header;

    assert_eq!(header.wav_table["0a"], "lower.wav");
    assert_eq!(header.wav_table["0A"], "upper.wav");
    assert_eq!(header.bmp_table["0b"], "lower.png");
    assert_eq!(header.bmp_table["0B"], "upper.png");
    assert_eq!((header.bpm_table["0c"], header.bpm_table["0C"]), (150.0, 180.0));
    assert_eq!((header.stop_table["0d"], header.stop_table["0D"]), (48.0, 96.0));
    assert_eq!(header.lnobj.as_deref(), Some("zZ"));
}
