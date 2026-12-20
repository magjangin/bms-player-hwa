use crate::bms::parser::types::{LaneObject, MeasureEvent, NoteKind};
use crate::bms::style::{map_channel_to_lane, ChannelNoteKind, PlayStyle};
use std::collections::{BTreeMap, HashMap};

pub(super) struct RawSlot {
    pub(super) k: usize,
    pub(super) n: usize,
    pub(super) val: String,
}

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    if a == 0 { 1 } else { a }
}

#[derive(Default)]
struct EventBuilder {
    measure: usize,
    fraction: (usize, usize),
    bgms: Vec<String>,
    lane_objs: Vec<LaneObject>,
    bga_base: Option<String>,
    bga_miss: Option<String>,
    bga_layer: Option<String>,
    bpm_hex: Option<f64>,
    bpm_table: Option<String>,
    stop_table: Option<String>,
}

pub(super) fn build_and_resolve_events(
    raw_channel_data: Vec<(usize, u8, RawSlot)>,
    play_style: PlayStyle,
    lnobj: Option<&String>,
    measure_lengths: &mut HashMap<usize, f64>,
) -> Vec<MeasureEvent> {
    let mut event_map: BTreeMap<(usize, usize, usize), EventBuilder> = BTreeMap::new();

    for (m_num, ch_num, slot) in raw_channel_data {
        let g = gcd(slot.k, slot.n);
        let num = slot.k / g;
        let den = slot.n / g;
        let key = (m_num, num, den);

        let entry = event_map.entry(key).or_insert_with(|| EventBuilder {
            measure: m_num,
            fraction: (num, den),
            ..Default::default()
        });

        match ch_num {
            1 => {
                entry.bgms.push(slot.val);
            }
            3 => {
                // Direct BPM change (hex 2 chars)
                if let Ok(bpm_val) = u64::from_str_radix(&slot.val, 16) {
                    if bpm_val > 0 {
                        entry.bpm_hex = Some(bpm_val as f64);
                    }
                }
            }
            4 => {
                entry.bga_base = Some(slot.val);
            }
            6 => {
                entry.bga_miss = Some(slot.val);
            }
            7 => {
                entry.bga_layer = Some(slot.val);
            }
            8 => {
                entry.bpm_table = Some(slot.val);
            }
            9 => {
                entry.stop_table = Some(slot.val);
            }
            ch if (11..=69).contains(&ch) => {
                if let Some(mapping) = map_channel_to_lane(play_style, ch) {
                    let note_kind = match mapping.kind {
                        ChannelNoteKind::VisibleNote => NoteKind::Regular,
                        ChannelNoteKind::InvisibleNote => NoteKind::Invisible,
                        ChannelNoteKind::LongNoteMarker => NoteKind::LongNoteStart, // Initially marked as start
                    };
                    let incoming = LaneObject {
                        lane: mapping.lane,
                        kind: note_kind,
                        wav_id: slot.val,
                        is_ln_marker: mapping.kind == ChannelNoteKind::LongNoteMarker,
                    };

                    // Spec 02 Section 8: Collision resolution at exact same lane & position
                    // Rules:
                    // - Invisible note: keep both
                    // - LN marker: replaces non-invisible, keeps incoming
                    // - Regular note + existing LN marker: drop regular note
                    // - Regular note + existing regular: replace existing with incoming
                    // - Regular note + existing invisible: keep both
                    let mut replace_idx = None;
                    let mut drop_incoming = false;

                    for (idx, existing) in entry.lane_objs.iter().enumerate() {
                        if existing.lane == incoming.lane {
                            if incoming.kind == NoteKind::Invisible || existing.kind == NoteKind::Invisible {
                                // Keep both!
                                continue;
                            }
                            if incoming.is_ln_marker {
                                // LN marker replaces existing non-invisible
                                replace_idx = Some(idx);
                                break;
                            } else if existing.is_ln_marker {
                                // Incoming regular note is discarded
                                drop_incoming = true;
                                break;
                            } else {
                                // Regular note overwrites existing regular note
                                replace_idx = Some(idx);
                                break;
                            }
                        }
                    }

                    if !drop_incoming {
                        if let Some(idx) = replace_idx {
                            entry.lane_objs[idx] = incoming;
                        } else {
                            entry.lane_objs.push(incoming);
                        }
                    }
                } else {
                    // Unmapped note channel is read as BGM
                    entry.bgms.push(slot.val);
                }
            }
            _ => {}
        }
    }

    // Convert map to sorted events list
    let mut events: Vec<MeasureEvent> = event_map
        .into_values()
        .map(|b| MeasureEvent {
            measure: b.measure,
            fraction: b.fraction,
            bgm_wavs: b.bgms,
            lane_objects: b.lane_objs,
            bga_base: b.bga_base,
            bga_miss: b.bga_miss,
            bga_layer: b.bga_layer,
            bpm_change_hex: b.bpm_hex,
            bpm_change_table: b.bpm_table,
            stop_table: b.stop_table,
        })
        .collect();

    // Sort events by measure and fraction (u128 avoids overflow on very wide slot counts)
    events.sort_by(|a, b| {
        a.measure.cmp(&b.measure).then_with(|| {
            ((a.fraction.0 as u128) * (b.fraction.1 as u128))
                .cmp(&((b.fraction.0 as u128) * (a.fraction.1 as u128)))
        })
    });

    // -------------------------------------------------------------
    // Long note resolution
    // 1. 5x/6x markers: For each lane, pair start and next marker as end.
    //    Unpaired last marker becomes regular note.
    // -------------------------------------------------------------
    let mut active_ln_starts: HashMap<usize, (usize, usize)> = HashMap::new(); // lane -> (event_idx, obj_idx)

    for ev_idx in 0..events.len() {
        for obj_idx in 0..events[ev_idx].lane_objects.len() {
            let obj = &events[ev_idx].lane_objects[obj_idx];
            if obj.is_ln_marker {
                let lane = obj.lane;
                if let Some((prev_ev, prev_obj)) = active_ln_starts.remove(&lane) {
                    // Pair as End
                    events[ev_idx].lane_objects[obj_idx].kind = NoteKind::LongNoteEnd;
                    events[prev_ev].lane_objects[prev_obj].kind = NoteKind::LongNoteStart;
                } else {
                    // First marker -> potential Start
                    active_ln_starts.insert(lane, (ev_idx, obj_idx));
                }
            }
        }
    }

    // Unpaired 5x/6x markers become regular notes
    for (_, (ev_idx, obj_idx)) in active_ln_starts {
        events[ev_idx].lane_objects[obj_idx].kind = NoteKind::Regular;
    }

    // -------------------------------------------------------------
    // 2. #LNOBJ resolution
    //    For regular notes whose wav_id == lnobj:
    //    If the immediately preceding object in the same lane is a Regular note,
    //    that note becomes Start, and this LNOBJ note becomes End.
    // -------------------------------------------------------------
    if let Some(lnobj_id) = lnobj {
        let mut last_lane_obj: HashMap<usize, (usize, usize)> = HashMap::new(); // lane -> (event_idx, obj_idx)

        for ev_idx in 0..events.len() {
            for obj_idx in 0..events[ev_idx].lane_objects.len() {
                let obj = &events[ev_idx].lane_objects[obj_idx];
                let lane = obj.lane;
                if obj.kind == NoteKind::Regular && obj.wav_id == *lnobj_id {
                    // Check if immediately preceding object in this lane was a Regular note
                    if let Some((prev_ev, prev_obj)) = last_lane_obj.get(&lane) {
                        if events[*prev_ev].lane_objects[*prev_obj].kind == NoteKind::Regular {
                            events[*prev_ev].lane_objects[*prev_obj].kind = NoteKind::LongNoteStart;
                            events[ev_idx].lane_objects[obj_idx].kind = NoteKind::LongNoteEnd;
                        }
                    }
                }
                last_lane_obj.insert(lane, (ev_idx, obj_idx));
            }
        }
    }

    // -------------------------------------------------------------
    // Post-processing:
    // If measure 0 contains any non-transparent note, insert an empty 4/4 measure at the front
    // (all measure numbers increment by 1).
    // -------------------------------------------------------------
    let has_non_transparent_note_in_m0 = events.iter().any(|ev| {
        ev.measure == 0 && ev.lane_objects.iter().any(|o| o.kind != NoteKind::Invisible)
    });

    if has_non_transparent_note_in_m0 {
        for ev in &mut events {
            ev.measure += 1;
        }
        let mut shifted_lengths = HashMap::new();
        for (m, l) in measure_lengths.drain() {
            shifted_lengths.insert(m + 1, l);
        }
        // Prepended empty measure 0 has length 1.0
        shifted_lengths.insert(0, 1.0);
        *measure_lengths = shifted_lengths;
    }

    events
}
