# bms player — 인수인계 문서 (AGENTS.md)

> 최종 갱신일 2026-12-31. `CREATE_NO_WINDOW` 일괄 적용·비동기 파일 열기 다이얼로그 개선 및 테스트/릴리즈 빌드 실측 결과를 반영했다.

## 0. 프로젝트 개요

- **무엇인가:** Rust로 만든 아케이드 BMS 플레이어. 오토플레이 반복 재생과 하이스피드(노트 간격) 조절만 지원. 계획·이력은 `계획문서.md`.
- **종류:** 단독 데스크톱 앱 (Rust `edition = 2021`, `Cargo.toml`)
- **git 원격:** `https://github.com/magjangin/bms-player-hwa.git` (PUBLIC, Git 태그/CI 없음)
- **브랜치 주의:** 로컬 `master` → 원격 `origin/main` 추적. 푸시 시 `git push origin master:main` 사용.
- **최근 커밋 (감사 직전 기준):**
  - `50f2be7 fix: audit safety, format resilience, performance, and docs`
  - `5b7045e docs: add English, Japanese and Simplified Chinese translations for docs`
  - `9d0f7a8 docs: add English, Japanese and Simplified Chinese READMEs`
  - `bee7e26 Merge branch 'refactor/split-large-files'`
  - `d9bb7fe refactor: split files exceeding 600 lines`
- **먼저 읽을 기존 문서:**
  - [README.md](README.md) (다국어: `README.en.md`, `README.ja.md`, `README.zh-CN.md`)
  - [계획문서.md](계획문서.md) (다국어: `계획문서.en.md`, `계획문서.ja.md`, `계획문서.zh-CN.md`)

## 1. 게임 버전 및 고정 여부

- 게임 모드가 아니므로 해당 없음.

## 2. 런타임 백엔드 및 디컴파일 경로

- 게임 모드가 아님. 런타임/언어: Rust (`rustc 1.99.1`, `Cargo.toml`).

## 3. 설계 의도와 우회 사유 (Rationale)

- **1P 전용 고정 (`src/bms/style.rs`, `src/bms/parser/mod.rs`):** 원래 명세(싱글/더블, 10K/14K)와 달리 `PlayStyle::is_double()`은 항상 `false`이며 `parse_bms`가 10K/14K를 5K/7K로 정규화한다. 2P 채널(`2x`/`4x`/`6x`)은 BGM으로 처리. 더블 플레이를 되살리려면 `is_double()`과 파서 정규화 두 곳만 되돌리면 된다.
- **오토플레이 + 하이스피드 전용 (`src/main.rs`):** 수동 플레이·마디 이동·음악 배속·레인 옵션 조작은 앱에서 제외되었다. 내부 모듈(`src/input`, `src/options`, `src/scroll`, `src/timing`)과 테스트는 라이브러리에 유지한다.
- **다중 인코딩 감지 (`src/bms/encoding.rs`):** BOM(UTF-32 LE/BE, UTF-8, UTF-16 LE/BE) → 64 KiB UTF-8 판별 → 깨진 바이트가 조금 섞인 UTF-8 → Shift-JIS(CP932)와 CP949 중 그 언어에 드문 글자(반각 가타카나, 확장 완성형 한글)가 적은 쪽. 두 코드 페이지는 서로의 바이트를 오류 없이 읽으므로 "오류가 없는 쪽"으로 고르면 안 된다(2026-12-27까지 한국어 채보가 모두 가타카나로 깨졌다). `as_chunks` 기반으로 정렬 미보장 슬라이스에서도 UB 없이 디코드한다. UTF-8 BOM 뒤 손상 바이트가 있으면 경고 출력 후 손실 폴백(`from_utf8_lossy`)으로 복구한다.
- **한글 UI (`src/render/font.rs`):** `fontdue` + 시스템 폰트(`malgun.ttf` → `malgunbd.ttf` → `gulim.ttc` → `arial.ttf`).
- **외부 도구 캐싱 (`src/render/bga.rs`):** `ffmpeg`/`ffprobe` 경로는 `OnceLock`으로 프로세스당 1회만 탐색하며, 프레임 채널은 `sync_channel(3)`으로 제한해 메인 스레드 정지 시 메모리 폭증을 방지한다.

## 4. 모듈 구조

- `src/main.rs`: 이벤트 루프, `PlaySession`, 자동 리플레이, 파일 열기/드래그&드롭, 로드 오류 로그
- `src/bms/encoding.rs`, `src/bms/preprocessor.rs`, `src/bms/style.rs`
- `src/bms/parser/`: `mod.rs`, `types.rs`, `events.rs`, `compensation.rs`
- `src/timing/mod.rs`, `src/scroll/mod.rs`, `src/judge/mod.rs`, `src/input/mod.rs`, `src/options/mod.rs`
- `src/audio/mod.rs`: `Arc<[u8]>` 제로카피 재생(`ArcBytes`), 하위 폴더 오디오 인덱스 1회 구축
- `src/render/`: `mod.rs`(`ScrollFrameCache` 누적 스크롤 조회), `bga.rs`, `canvas.rs`, `font.rs`, `hud.rs`, `procedural.rs`, `standby.rs`
- `tests/`: `test_vectors.rs`(18), `test_vectors_extended.rs`(22), `render_snapshot_test.rs`(4)

## 5. 해결된 이슈 및 남은 주의사항

- **해결됨 (2026-12-26 감사):**
  - `src/bms/parser/mod.rs`: 헤더 파싱 시 선행 공백 제거 후 `cmd_raw.len()` 기준으로 슬라이싱해 UTF-8 문자 경계 패닉 및 오프셋 오차 수정, 1패스 `#WAV`/`#BMP` 3자리 감지 `String` 힙 할당 제거, 데이터 라인 채널 `bytes[4..6]` ASCII 숫자 검증 추가.
  - `src/bms/mod.rs`, `src/audio/mod.rs`, `src/main.rs`: `is_safe_relative_asset_path` 추가(Windows 예약 장치명 `CON`/`PRN`/`AUX`/`NUL`/`CONIN$`/`CONOUT$`/`COM1..9`/`LPT1..9`, 끝 점/공백, `..`, 절대경로, NUL 차단). 오디오 로딩 256 MiB 상한, 디렉터리 탐색 깊이 상한(16)·심볼릭 링크 스킵, `AudioEngine::sample_path` 캐싱으로 BGM 길이 조회 시 중복 디스크 스캔 제거, 볼륨/재생속도 비유한수 가드.
  - `src/render/bga.rs`: 정적 이미지 `image::Limits`(8192×8192, 128 MiB) OOM 방어, 비디오 프레임 버퍼 재사용 채널(`recycle_tx`/`recycle_rx`) 도입으로 30 fps 힙 할당 폭증 제거, `stop()` 시 채널 선(先) 닫기 및 `active_video_path` 정리, `ffmpeg`/`rodio` 길이 파싱 비유한수·음수 가드.
  - `src/render/canvas.rs`: `Color` `Debug` derive 추가, `Color::lerp` `NaN` 가드, `Canvas::new` `checked_mul`, `fill_rect`/`fill_rect_additive`/`blit_rgba`/`draw_circle_additive` `saturating_*` 및 `i64` 거리 계산으로 정수 오버플로우 차단.
  - `src/render/font.rs`, `src/render/hud.rs`, `src/render/procedural.rs`, `src/render/mod.rs`, `src/scroll/mod.rs`, `src/timing/mod.rs`, `src/judge/mod.rs`: `size_pt`/`high_speed`/`note_timing_offset_ms`/`lift_pct`/`delta_ms`/`progress`/`age_ms`/`gauge`/`total`/`measure_lengths`/`s` 등 비유한수·경계 가드, `max_ex` `saturating_mul`, `explosions` 상한(256), `notes.get(start_idx)` 안전 접근.
  - `tests/test_vectors_extended.rs`: UTF-8/선행 공백 헤더, `is_safe_relative_asset_path`, `Canvas`/수학 비유한수·오버플로우 회귀 테스트 3개 추가 (총 40개).
  - `src/render/bga.rs`: `find_tool`(5초)·`query_media_duration_ms`(10초) 외부 프로세스(`ffmpeg`/`ffprobe`) 호출에 타임아웃(`run_with_timeout`, 초과 시 `kill`+`wait`) 추가, `load_video`의 `start_offset_ms` 비유한수(`NaN`/`Inf`) 가드 추가.
  - `src/render/font.rs`: `draw_ascii_fallback` 숫자 분기의 `unwrap()` 제거.
- **해결됨 (2026-12-24 감사):**
  - `src/bms/parser/mod.rs`: 3자리 `#WAV`/`#BMP` 정의 감지를 분리(`has_len3_wav` / `has_len3_bmp`)해, 3자리 `#BMP`만 있는 차트에서 짝수 길이 BGA 채널(`04`/`06`/`07`)이 2자리로 오파싱되거나 2자리 `#WAV` 노트 채널이 3자리로 오인되는 버그 수정(반대 경우도 차단).
  - `src/bms/parser/compensation.rs`: `bmp_table` 자동 BGA 영상 탐색 시 키 ID 정렬을 적용해 결정론적 선택 보장.
  - `tests/test_vectors_extended.rs`: `test_len3_wav_and_bmp_scoped_separately` 회귀 테스트 추가.
- **해결됨 (2026-12-20 감사):**
  - `src/bms/encoding.rs`: UTF-16/UTF-32 BOM 디코드의 `unsafe from_raw_parts` 정렬 UB 제거(`as_chunks`), UTF-8 BOM 손상 바이트 손실 폴백.
  - `src/bms/preprocessor.rs`: 중첩 `#RANDOM`/`#IF`/`#ENDIF` 스택 분리, `#ELSEIF`의 `None == None` 오매칭 차단. `#SETRANDOM n`은 난수 대신 그 값을 쓴다(2026-12-27, 예전에는 갈래가 모두 사라져 채보를 못 열었다).
  - `src/bms/parser/mod.rs`: `#BPM`/`#BPMxx`/`#STOPxx`/`#TOTAL`/채널 `02` 유한수·범위 검증, 미사용 `_upper` 할당 제거, `#BASE 62` 공백 처리 보강.
  - `src/bms/parser/events.rs`: 분수 정렬 비교 `u128` 전환(오버플로 방지).
  - `src/bms/parser/compensation.rs`: 폴더 자동 BGA 탐색 결과 정렬로 결정론적 선택 보장.
  - `src/timing/mod.rs`: `base_bpm` 0/NaN/Inf 방어, `calculate_measure_starts` O(R³) → O(R + LN) 개선.
  - `src/scroll/mod.rs`, `src/render/mod.rs`: 이진 탐색 및 프레임당 누적 스크롤 캐시(`ScrollFrameCache`)로 O(N·R) 병목 해소, `lane >= 20` 경계 가드.
  - `src/audio/mod.rs`: `(**data).clone()` 제거(`ArcBytes` 제로카피), 누락 음원 재귀 탐색 시 디렉터리 인덱스 1회 생성.
  - `src/render/bga.rs`: `ffmpeg`/`ffprobe` 탐색 `OnceLock` 캐시, `stop()`·실패 경로 `child.wait()` 좀비 방지, `sync_channel(3)` 상한, 길이 파싱 유한수 검증.
  - `src/render/canvas.rs`: `blit_rgba` 입력 버퍼 길이 검증 추가.
  - `src/render/procedural.rs`: `3.141` → `std::f32::consts::PI` (clippy 오류 해소), `draw_ln_body` 사인파 프로파일 사전 계산.
  - `src/options/mod.rs`: `LaneOption::OddEven`의 `n <= 3` 무한 루프 방지.
  - `src/judge/mod.rs`: `lane >= 20` 경계 가드, 도달 불가 분기 제거.
  - `src/main.rs`: 판정 팝업이 매 프레임 `age_ms = 0`으로 고정되던 버그 수정(새 `hit_events` 발생 시에만 트리거), `is_video_file` 통합, 차트 로드/재시작 실패 `eprintln!` 출력.
- **2026-12-31 감사 (`src/render/bga.rs`, `src/main.rs`):**
  - `bms_player::render::bga::apply_no_window` 헬퍼를 추가해 Windows `CREATE_NO_WINDOW`(`0x0800_0000`)를 모든 `Command::new` 5곳(`src/main.rs` `powershell`, `src/render/bga.rs` `find_tool`·`load_video`·`ffprobe`·`ffmpeg`)에 일괄 적용하여 콘솔 팝업 및 Windows Terminal `0x800700e8` 오류 유발 가능성을 제거했다.
  - `open_bms_file_dialog()`를 백그라운드 스레드 + `mpsc::Receiver` 비동기 폴링(`spawn_bms_file_dialog`)으로 전환하고 `-STA` 및 숨김 `TopMost` 소유자 폼(`Dispose` 정리)을 적용해 메인 이벤트 루프 정지와 중복 다이얼로그 호출을 방지했다.
- **2026-12-28 `#BASE 62` 번호와 해석기 정리 (`src/bms/parser/mod.rs`):** `#WAV`·`#BMP`·`#BPM`·`#STOP` 번호를 대문자로 바꾼 명령어에서 떼는 바람에 `0a`가 `0A`로 등록됐다. `#BASE 62` 채보에서 `0a` 노트는 소리가 없고, 둘 다 있으면 뒤의 것이 이겼다. 적힌 그대로에서 떼게 고쳤다. 같은 때 326줄이던 `parse_bms`를 `IndexFormat`(자릿수·대소문자)·`ChannelData`(데이터 줄)·`HeaderReader`(헤더)로 나눴고, `#BASE 62`가 아닌 무작위 채보 6만 개와 실제 채보 43개에서 결과가 이전과 같음을 확인했다.
- **남은 리스크 / 미확인:**
  - `ScrollCalculator::compute_distance`는 BPM 변경과 STOP이 동일 행에 있을 때 `row.stop_ms`를 변경 전 `bpm_during`으로 차감한다(기존 동작 유지). 변경 시 기존 차트 스크롤 감각이 달라질 수 있어 사용자 확인 전 미수정.
  - `render_frame`은 `compute_distance`/`ScrollFrameCache`에 `base_bpm` 대신 `timeline.stats.main_bpm_time`을 전달한다(기존 동작 유지).
  - 실제 오디오·BGA 영상이 있는 차트의 실기 재생 및 `ffprobe` 기반 자동 리플레이 시점은 미확인.
  - `T11`~`T13`(판정·게이지·스코어) 기대값은 손계산 기준이며 별도 참조 실행 교차 검증은 없다.

## 6. 빌드·검증 명령 및 배포 경로

- 테스트: `cargo test` (총 **45개**: `test_vectors` 18 + `test_vectors_extended` 23 + `render_snapshot_test` 4)
- 정적 검사: `cargo clippy --all-targets`
- 릴리즈 빌드: `cargo build --release` (출력: `target\release\bms-player.exe`, 미추적 `/target`)

> **쓰는 실행 파일은 `publish\bms-player.exe`에 둔다(Git 제외, 2026-12-26):** `target`은 디스크를 정리할 때 통째로 지워져 EXE까지 두 번 사라졌다. 새로 빌드하면 `target\release`의 EXE를 `publish`로 복사한다.

## 7. 다음 작업자에게

- 작업 전 `README.md`, `계획문서.md`, 본 문서를 먼저 확인한다.
- 푸시는 `master`를 원격 `main`으로 보낸다 (`git push origin master:main`).
- `ScrollCalculator`의 STOP+BPM 동시 행 처리나 `render_frame`의 `main_bpm_time` 전달 변경은 실기 차트 비교 후 결정한다.
