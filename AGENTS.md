# bms player — 인수인계 문서 (AGENTS.md)

> 작성일 2026-11-15. 폴더의 코드·프로젝트 파일·기존 문서와 실제 게임 설치 폴더(Steam `.acf`, `UnityPlayer.dll`, `MelonLoader.dll`)를 읽어 정리했다.
> 이 문서 작성 시점에 인게임 재검증은 하지 않았다. **"실측"** 표시는 디스크에서 직접 읽은 값, **"미확인"**은 다음 세션에서 확인할 항목이다.

## 0. 프로젝트 개요

- **무엇인가:** Rust로 만든 아케이드 BMS 플레이어. 원본 코드·디컴파일 없이 관찰 가능한 동작과 수학적 명세만으로 구현(클린룸). 오토플레이 반복 재생과 하이스피드 조절만 지원. 계획은 `계획문서.md`.
- **종류:** 게임 모드가 아닌 앱/도구
- **최근 수정일(파일 기준):** 2026-11-05
- **git 원격:** `H:\local-repos\bms`
- **최근 커밋:**
  - `625712a Add GitHub Sponsors funding configuration`
  - `10800cf Remove clean-room wording from titles, docs and test fixtures`
  - `be21878 Rename spec_test_vectors.rs to test_vectors.rs and drop spec notes from docs`
  - `26941f0 Remove remaining spec citations from comments and docs`
  - `308106e Remove spec folder and clean up spec citations in docs`
- **먼저 읽을 기존 문서:**
  - [README.md](README.md)
  - [계획문서.md](계획문서.md)

## 1. 게임 버전 및 고정 여부

- 게임 모드가 아니므로 해당 없음.

## 2. 런타임 백엔드 및 디컴파일 경로

- 게임 모드가 아님. 런타임/언어: Rust (`Cargo.toml`)

## 3. 설계 의도와 우회 사유 (Rationale)

코드 주석과 기존 문서에서 작성자가 남긴 의도·주의 문장을 그대로 옮겼다(파일:줄).

- `README.md:7` — 명세 이탈 (의도된 변경)**
- `README.md:20` — 다중 인코딩 자동 감지**: BOM (UTF-8, UTF-16 LE/BE, UTF-32 LE/BE) 우선 처리 및 64 KiB 유효성 검사 기반 UTF-8 자동 판별, Shift-JIS (CP932) 폴백.
- `README.md:56` — 한글 UI**: `fontdue`와 시스템 폰트(`C:\Windows\Fonts\malgun.ttf` 우선, 없으면 `malgunbd.ttf` → `gulim.ttc` → `arial.ttf` 순으로 폴백)로 한글 곡명/아티스트와 UI 문구를 렌더링합니다.
- `계획문서.md:64` — 명세 이탈**: 원래 명세(건반 싱글/더블 지원, 10키·14키 레인 배치)와 달리 1P 전용으로 고정했다. 사용자 요청에 따른 의도된 변경이며, 더블 플레이를 되살리려면 `is_double()`과 파서 정규화 두 곳만 되돌리면 된다. 수동 플레이·수동 재시작·마디 이동 등도 같은 요청으로 앱에서 제외했다.

## 4. 핵심 훅 시그니처와 주입 파이프라인

- **주요 소스 파일(큰 순):**
  - `src\bms\parser.rs`
  - `src\render\mod.rs`
  - `tests\test_vectors.rs`
  - `src\main.rs`
  - `src\judge\mod.rs`
  - `src\render\procedural.rs`
  - `src\timing\mod.rs`
  - `src\render\font.rs`
  - `src\render\bga.rs`
  - `src\render\canvas.rs`
  - `src\options\mod.rs`
  - `src\audio\mod.rs`

## 5. 시도했다가 실패한 것들 (Dead Ends)

코드 주석과 기존 문서에서 실패·크래시·금지 관련 문장을 그대로 옮겼다(파일:줄). 같은 방법을 다시 시도하기 전에 해당 위치를 읽을 것.

- `README.md:96` — T24**: 롱노트와 일반 노트 위치 겹침, `#LNOBJ` 투명 노트 예외 검증 (테스트 2개).
- `계획문서.md:4` — 명세를 기준으로 BMS 플레이어(Rust)의 누락 요구사항과 명백한 버그를 정리하고, 명세 검증 벡터 전체를 테스트로 확인한다.
- `계획문서.md:62` — `AudioEngine::play_sound`는 키음마다 원본 바이트를 복제한다 (`(**data).clone()`). 명백한 버그는 아니므로 이번 작업에서 건드리지 않았다.

## 6. 빌드 명령 및 배포 경로

- Rust: `cargo build --release` (실행: `cargo run --release`)

## 7. 다음 작업자에게

- 작업 전 기존 문서(0절)부터 읽는다.
- 인게임 동작을 확인하면 3·5절의 **미확인** 항목을 실제 내용으로 바꾼다.
