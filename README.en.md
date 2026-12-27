[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> This is a translation of the Korean README.

# BMS Player (Rust Edition)

An arcade BMS player implemented in Rust, based solely on observable behavior and a mathematical specification, without any original code or decompiled output.

**This app does two things: it plays a chart in autoplay (automatically restarting from the beginning when the song ends), and it adjusts the hi-speed (note spacing).** All other extra features have been removed from the app (see [Removed features](#-removed-features) below).

> **Deviations from the specification (intentional changes)**
> - **1P only**: Unlike the original specification (single/double support, 10-key and 14-key lane layouts), double play is not supported.
>   - The parser normalizes 10-key/14-key charts to 5-key/7-key (`src/bms/parser/mod.rs` `parse_bms`).
>   - `PlayStyle::is_double()` always returns `false` (`src/bms/style.rs`).
>   - 2P channels (`2x`/`4x`/`6x`) are not mapped to lanes and are played as BGM.
>   - To bring back double play, you only need to revert two places: `is_double()` and the parser normalization.
> - **Autoplay only**: The original specification's manual play, measure navigation, music playback speed and lane option controls are not wired into the app. Restarting happens only through the automatic replay when the song ends.

---

## 🌟 Key features

### 1. Strict parser and encoding engine (`src/bms/`)
- **Automatic multi-encoding detection**: BOM (UTF-8, UTF-16 LE/BE, UTF-32 LE/BE) is handled first, then UTF-8 is auto-detected through a 64 KiB validity check, with Shift-JIS (CP932) as the fallback.
- **Conditional preprocessing**: Supports nested `#RANDOM n` · `#SETRANDOM n` and `#IF` / `#ELSEIF` / `#ELSE` / `#ENDIF`.
- **Slot modes**: Automatically detects 2-digit and 3-digit slot width modes.
- **Collisions and long notes**: Handles the priority rules for collisions at the same lane/position, the 5x/6x markers, and the `#LNOBJ` rule that joins the end to the preceding regular note as its start.
- **Measure 0 correction**: If measure 0 contains a non-invisible note, an empty 4/4 leading measure is automatically inserted.
- **Automatic style detection**: Detects 5-key, 7-key, 10-key, 14-key and 9-button (standard/BME) from the channels that appear. 10-key/14-key are normalized to 5-key/7-key right after detection (1P only), and note channels that cannot be mapped are converted to BGM.
- **Automatic BGM/BGA correction**: For charts without channel 01 (BGM), `music`/`bgm`-style audio files not used as keysounds are automatically attached at measure 0; for charts without a BGA, video or image files such as `video.mp4` are attached at measure 0.

### 2. Precise chart timing and scroll model (`src/timing/`, `src/scroll/`)
- **Tick-based time calculation**: 1 measure = 192 ticks; millisecond precision based on the formula $time = tick \times 60000 / (b \times 48)$ ms.
- **Dynamic events**: Supports hexadecimal direct BPM (03), table-referenced extended BPM (08), STOP (09, stops in ticks), and mirror-reflected scrolling for negative BPM.
- **BPM statistics**: Derives min / max / main (by time) / main (by notes) BPM.
- **Hi-speed**: In the note scroll distance $D = \lceil B_{off} + b \cdot H \cdot F \cdot (T - R - N) / 1000 - S_{off} \rceil$, $H$ (hi-speed) is adjusted with keys. Default 2.5, in steps of 0.25, range 0.25–10.0.

### 3. Judgment and gauge/score system (`src/judge/`)
- **Judgment windows per `#RANK`**: Window tables for Very Hard (0), Hard (1), Normal (2) and Easy (3), plus multipliers for scratch (1.1–1.2x) and long note ends (1.2–1.5x).
- **Target selection and late-note yielding**: Algorithm for early targeting and yielding late notes that fall outside GOOD.
- **Long notes**: Behaves as legacy long notes (start on hold, confirmed at the end). The new long note mode (two independent judgments for start and end) is implemented in the engine but cannot be selected in the app.
- **Gauge floor rule**: Initial value 20; follows the floor rule under which the gauge never drops below 2% when decreased by BAD/POOR/EMPTY POOR.
- **EX Score & combo**: Counts PGREAT (+2) and GREAT (+1). Because it is autoplay, the on-screen judgments and score always rise on a perfect-score basis.

### 4. Multi-source audio engine (`src/audio/`)
- **Wide format support**: Decodes WAV, OGG, FLAC and MP3, with memory-resident polyphonic playback.
- **Smart resource lookup**: Case-insensitive, cycles through alternative extensions (`.wav`, `.ogg`, `.flac`, `.mp3`), and searches subfolders recursively.
- **Volume structure**: Master / keysound / BGM volumes are separate; the master volume is fixed at 50% (no key to adjust it).

### 5. Arcade visual design (custom procedural renderer, `src/render/`)
- **1280×720 virtual canvas**: Letterboxed rendering on a hardware-accelerated surface.
- **Procedural 3D notes**: Vertical sine-wave profile $s(t) = 0.72 + 0.38 \sin(\pi t)$, top highlight, bottom shadow, 2px rounded corners.
- **Laser key beams**: Key beams running from the judgment line to the top of the play area, plus a judgment line flare. They light up when a note is judged and fade out over 120 ms.
- **Judgment burst effect**: Rays in 8 directions, double shockwave rings, and scattering spark particles.
- **3D keycap housing & turntable disc**: Keys sink 3px and glow on input; the turntable rotates on scratch input.
- **50-segment life gauge**: Tick mark at the 80% clear line, teal/amber dual gradient.
- **Ghost-digit readout**: Unlit digits `#262038` + lit digits `#FFEFD0` + amber glow.
- **Judgment typography**: Outline + gradient, positioned so it does not overlap the combo number.
- **Progress display**: Notes processed so far / total notes (e.g. `571 / 639`), and the current hi-speed (`노트 간격: x2.50`, "note spacing").
- **Korean UI**: Renders Korean song titles/artists and UI text with `fontdue` and system fonts (`C:\Windows\Fonts\malgun.ttf` first; if missing, falls back in the order `malgunbd.ttf` → `gulim.ttc` → `arial.ttf`).
- **BGA**: Plays static images and videos (`video.mp4`, etc.) in a 480×480 BGA area.
- **Automatic replay**: When the song ends, it automatically restarts from the beginning after 1.2 seconds. The "end" is not the last note but the point at which the BGM audio and the BGA video have actually finished playing. The hi-speed you set is kept across restarts.
- **Standby screen**: A centered control guide card (hi-speed, autoplay), click the screen to open a file, and file drag & drop.

---

## 🧪 Tests

`cargo test` runs a total of **44** tests, and all of them pass.

| File | Count | Contents |
|---|---|---|
| `tests/test_vectors.rs` | 18 | Specification test vectors T1–T7, T9–T13, T17, T19–T23 |
| `tests/test_vectors_extended.rs` | 22 | Extended vectors T8, T14–T16, T18, T24 (2) + BGM/BGA correction + 1P-only enforcement + 9 regression tests (encoding/preprocessor/headers/lane option/scroll/3-digit index scoping/UTF-8 header/asset path safety/non-finite & overflow guards) |
| `tests/render_snapshot_test.rs` | 4 | Generates standby/play screen snapshot PNGs (`target/`), checks that a 14-key chart renders only the 1P lanes, and BGA playback state |

### Specification test vectors (`tests/test_vectors.rs`, `tests/test_vectors_extended.rs`)
- **T1**: Verifies basic timing (2000, 3000 ms) and insertion of an empty leading measure when measure 0 has notes.
- **T2**: Verifies a BPM change (120 -> 240) and statistics (min 120, max 240).
- **T3**: Verifies note timings (2000, 2500, 3000, 4500 ms) after processing a STOP (96 ticks = 1000 ms).
- **T4**: Verifies ticks/time (2000, 2500 ms) when a measure length multiplier (0.5) is applied.
- **T5**: Verifies 5x long note marker pairing, `#LNOBJ` conversion, and that unpaired markers stay regular notes.
- **T6**: Verifies the priority for collisions at the same position (regular notes overwrite, invisible notes coexist).
- **T7**: Verifies deterministic branch execution of `#RANDOM 1`.
- **T8**: Verifies case-insensitive indices (`0a` = `0A`) when base-62 is not declared.
- **T9**: Verifies that no leading measure is inserted when measure 0 contains only BGM (BGM at time 0, note at 4000 ms).
- **T10**: Verifies style detection (`detect_play_style`) for 5K, 7K, 9B (BME/standard), 10K and 14K. The 1P normalization after detection is checked by a separate 1P-only test.
- **T11**: Verifies the Rank 2 Normal judgment windows (18, 40, 100, 200 ms) and the scratch/long note end multipliers.
- **T12**: Verifies gauge increases/decreases and the 2% floor protection rule.
- **T13**: Verifies EX score calculation.
- **T14**: Verifies the total note count per long note mode (new 4, legacy 3).
- **T15**: Verifies time conversion for music playback speed `s = 2^(k/12)` and the BPM multiplier (library feature, not used in the app).
- **T16**: Verifies scroll distance (no lock / main-time lock / regular speed, hi-speed).
- **T17**: Verifies the lane option invariant (mirror permutation `[7, 6, 5, 4, 3, 2, 1]`) (library feature, not used in the app).
- **T18**: Verifies the judgment of lanes held down at the start of a measure for long notes spanning multiple measures.
- **T19**: Verifies time progression with a negative BPM (-60) (|-60|) and statistics (min -60, max 120).
- **T20**: Verifies time calculation for hexadecimal direct BPM (3C = 60).
- **T21**: Verifies that, when a STOP and a BPM change are at the same position, the STOP is converted using the BPM after the change.
- **T22**: Verifies automatic absorption into BGM of note channels not in the style table.
- **T23**: Verifies parsing in 3-digit slot mode.
- **T24**: Verifies overlap between long notes and regular notes at the same position, and the exception for `#LNOBJ` invisible notes (2 tests).
- **Additional**: Verifies automatic BGM audio / BGA video correction.
- **Additional (1P only)**: Verifies 10K/14K normalization, `is_double()` always being `false`, and BGM handling of 2P channels.

> Note: The expected values for T11–T13 (judgment, gauge, score) were values written in the original specification only from hand calculations, so they have not been cross-checked by actual execution.

---

## 🎮 Controls

| Action | Keys |
|---|---|
| **Lower hi-speed (note spacing)** | `1` · `F3` · `[` (−0.25, min 0.25) |
| **Raise hi-speed (note spacing)** | `2` · `F4` · `]` (+0.25, max 10.0) |
| **Open a chart** | Click the screen (standby screen) / the [다른 BMS 차트 불러오기] ("Load another BMS chart") button below the BGA / file drag & drop |
| **Play the built-in demo** | `Space` or `D` on the standby screen |

Autoplay and automatic replay are always on and need no separate controls (there is no key to turn them off).

## 🗑 Removed features

The features below have been removed from the app's key input, options and screens. The internal modules (`src/input`, `src/options`, `src/scroll`, `src/timing`, etc.) and their tests remain in the library as they are, so they can be wired back in later.

- Manual play (key and scratch input, F10 autoplay toggle, `-TESTPLAY`)
- Music playback speed (`7`/`8`)
- Measure navigation (`↑`/`↓`, `Shift`+`↑`/`↓`, `PageUp`/`PageDown`) and manual restart (`Space`/`F5`)
- Lane options such as random/mirror (`F8`/`F9`/`Backspace`, `-RANMIR`)
- Hi-speed lock mode (`5`/`6`)
- Master volume adjustment (`3`/`4`)
- The automatic replay on/off toggle (`F7`) and the on-screen replay badge (replay itself is always on)
- Command-line options `-S` (start measure), `-L` (long note mode), `-FLIP`, `-RANMIR`, `-TESTPLAY`
- On-screen display: long note mode, speed lock, lane option and autoplay/replay badges, FAST/SLOW badges

---

## 🚀 How to run

### Build and test
```powershell
cargo test            # Run 44 tests (all pass)
cargo build --release # Produce an optimized release binary
```

### Run
```powershell
# Launch the standby screen (drag & drop a BMS file onto the window, or press Space/D to play the built-in demo)
.\target\release\bms-player.exe

# Play a specific BMS file
.\target\release\bms-player.exe "C:\Path\To\song.bms"
```

The only command-line argument is a single BMS file path; options starting with `-` or `/` are ignored.

### External dependencies
- **Windows-specific parts**: The file picker calls PowerShell (`System.Windows.Forms`), and fonts are looked up in `C:\Windows\Fonts`.
- **ffmpeg / ffprobe (optional)**: Used for BGA video playback (ffmpeg) and for measuring video/audio length (ffprobe) to determine when to auto-replay. They are looked up in `C:\ffmpeg\bin\` or `PATH`; if they are missing, videos are not played, and a static thumbnail image is shown only if one exists. If the length cannot be determined, the replay is timed based on the note length.
