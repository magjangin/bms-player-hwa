// Input handling and key mapping per spec/10-input-and-config.md

use crate::bms::style::PlayStyle;
use std::collections::HashSet;
use winit::event::VirtualKeyCode;

pub struct InputState {
    pub held_keys: HashSet<VirtualKeyCode>,
    pub just_pressed: HashSet<VirtualKeyCode>,
    pub just_released: HashSet<VirtualKeyCode>,
}

impl InputState {
    pub fn new() -> Self {
        Self {
            held_keys: HashSet::new(),
            just_pressed: HashSet::new(),
            just_released: HashSet::new(),
        }
    }

    pub fn reset_frame(&mut self) {
        self.just_pressed.clear();
        self.just_released.clear();
    }

    pub fn on_key_event(&mut self, key: VirtualKeyCode, is_down: bool) {
        if is_down {
            if self.held_keys.insert(key) {
                self.just_pressed.insert(key);
            }
        } else {
            if self.held_keys.remove(&key) {
                self.just_released.insert(key);
            }
        }
    }

    pub fn is_held(&self, key: VirtualKeyCode) -> bool {
        self.held_keys.contains(&key)
    }

    pub fn is_just_pressed(&self, key: VirtualKeyCode) -> bool {
        self.just_pressed.contains(&key)
    }

    pub fn is_just_released(&self, key: VirtualKeyCode) -> bool {
        self.just_released.contains(&key)
    }
}

pub struct KeyLayout {
    // lane -> primary keycode
    lane_keys: [Option<VirtualKeyCode>; 20],
}

impl KeyLayout {
    pub fn default_for_style(style: PlayStyle) -> Self {
        let mut keys = [None; 20];

        // 1P Scratch: Left Shift
        keys[0] = Some(VirtualKeyCode::LShift);
        // 1P Keys 1..7: Z, S, X, D, C, F, V
        keys[1] = Some(VirtualKeyCode::Z);
        keys[2] = Some(VirtualKeyCode::S);
        keys[3] = Some(VirtualKeyCode::X);
        keys[4] = Some(VirtualKeyCode::D);
        keys[5] = Some(VirtualKeyCode::C);
        keys[6] = Some(VirtualKeyCode::F);
        keys[7] = Some(VirtualKeyCode::V);

        match style {
            PlayStyle::Style5Key | PlayStyle::Style10Key => {
                keys[6] = None;
                keys[7] = None;
            }
            PlayStyle::Style7Key | PlayStyle::Style14Key => {}
            PlayStyle::Style9ButtonStandard | PlayStyle::Style9ButtonBme => {
                keys[0] = None;
                keys[8] = Some(VirtualKeyCode::G);
                keys[9] = Some(VirtualKeyCode::B);
            }
        }

        Self { lane_keys: keys }
    }

    pub fn get_key_for_lane(&self, lane: usize) -> Option<VirtualKeyCode> {
        if lane < 20 {
            self.lane_keys[lane]
        } else {
            None
        }
    }

    pub fn get_lane_for_key(&self, key: VirtualKeyCode) -> Option<usize> {
        for (lane, &k) in self.lane_keys.iter().enumerate() {
            if k == Some(key) {
                return Some(lane);
            }
        }
        None
    }
}
