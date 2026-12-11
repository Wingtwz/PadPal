use crate::profile::{Action, Profile};
use std::time::{Duration, Instant};

pub trait Output {
    fn key(&mut self, key: u16, pressed: bool) -> bool;
    fn click(&mut self, right: bool);
}

pub struct Engine<'a> {
    profile: &'a Profile,
    pub desktop_on: bool,
    previous: Vec<bool>,
    initialized: bool,
    shortcut_latched: bool,
    shortcut_started: Option<Instant>,
    holds: Vec<Option<bool>>,
    pressed: Vec<u16>,
    desired: Vec<u16>,
}

impl<'a> Engine<'a> {
    pub fn new(profile: &'a Profile) -> Self {
        Self {
            profile,
            desktop_on: profile.desktop_on_start,
            previous: vec![false; profile.controls.len()],
            initialized: false,
            shortcut_latched: false,
            shortcut_started: None,
            holds: vec![None; profile.controls.len()],
            pressed: Vec::new(),
            desired: Vec::new(),
        }
    }

    pub fn reset(&mut self, output: &mut impl Output) {
        self.initialized = false;
        self.shortcut_started = None;
        self.holds.fill(None);
        self.desired.clear();
        let mut index = self.pressed.len();
        while index != 0 {
            index -= 1;
            if output.key(self.pressed[index], false) {
                self.pressed.remove(index);
            }
        }
    }

    pub fn keyboard_trigger(&self, down: &[bool], suspended: bool) -> Option<usize> {
        if !self.initialized {
            return None;
        }
        let map = if self.profile.shift.is_some_and(|index| down[index]) {
            &self.profile.shift_map
        } else if self.desktop_on && !suspended {
            &self.profile.desktop
        } else {
            return None;
        };
        down.iter().enumerate().position(|(index, active)| {
            *active && !self.previous[index] && matches!(map.get(&index), Some(Action::Keyboard))
        })
    }

    pub fn update(
        &mut self,
        down: &[bool],
        suspended: bool,
        now: Instant,
        output: &mut impl Output,
    ) -> (bool, bool) {
        let any = self.profile.toggle.iter().any(|&index| down[index]);
        if !self.initialized {
            self.reset(output);
            self.previous.copy_from_slice(down);
            self.shortcut_latched = any;
            self.initialized = true;
            return (false, false);
        }
        let mut changed = false;
        if suspended || !any {
            self.shortcut_latched = any;
        }
        if self.shortcut_latched || !self.profile.toggle.iter().all(|&index| down[index]) {
            self.shortcut_started = None;
        } else if now.duration_since(*self.shortcut_started.get_or_insert(now))
            >= Duration::from_secs(1)
        {
            self.desktop_on = !self.desktop_on;
            self.shortcut_latched = true;
            changed = true;
        }

        let desktop = self.desktop_on && !suspended;
        let shift = self.profile.shift.is_some_and(|index| down[index]);
        let map = if shift {
            Some(&self.profile.shift_map)
        } else if desktop {
            Some(&self.profile.desktop)
        } else {
            None
        };
        self.desired.clear();
        for (index, &active) in down.iter().enumerate() {
            if !active || map.is_none() || self.holds[index] != Some(shift) {
                self.holds[index] = None;
            }
            if active {
                if let Some(Action::Keys { keys, hold: true }) = map.and_then(|m| m.get(&index)) {
                    if !self.previous[index] || self.holds[index].is_some() {
                        self.holds[index] = Some(shift);
                        append_unique(&mut self.desired, keys);
                    }
                }
            }
        }
        if !apply(&mut self.pressed, &self.desired, output) {
            self.reset(output);
            return (desktop, changed);
        }

        for (index, &active) in down.iter().enumerate() {
            if !active || self.previous[index] {
                continue;
            }
            match map.and_then(|m| m.get(&index)) {
                Some(Action::Keys { keys, hold: false }) => {
                    let held = self.desired.len();
                    append_unique(&mut self.desired, keys);
                    let pressed = apply(&mut self.pressed, &self.desired, output);
                    self.desired.truncate(held);
                    if !pressed || !apply(&mut self.pressed, &self.desired, output) {
                        self.reset(output);
                        return (desktop, changed);
                    }
                }
                Some(Action::Click { right }) => output.click(*right),
                _ => {}
            }
        }
        self.previous.copy_from_slice(down);
        (desktop, changed)
    }
}

fn append_unique(destination: &mut Vec<u16>, keys: &[u16]) {
    for &key in keys {
        if !destination.contains(&key) {
            destination.push(key);
        }
    }
}

fn apply(pressed: &mut Vec<u16>, desired: &[u16], output: &mut impl Output) -> bool {
    for index in (0..pressed.len()).rev() {
        let key = pressed[index];
        if !desired.contains(&key) {
            if !output.key(key, false) {
                return false;
            }
            pressed.remove(index);
        }
    }
    for &key in desired {
        if !pressed.contains(&key) {
            if !output.key(key, true) {
                return false;
            }
            pressed.push(key);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Recording(Vec<(u16, bool)>, Vec<bool>);
    impl Output for Recording {
        fn key(&mut self, key: u16, pressed: bool) -> bool {
            self.0.push((key, pressed));
            true
        }
        fn click(&mut self, right: bool) {
            self.1.push(right);
        }
    }

    #[test]
    fn keyboard_uses_fresh_presses_in_the_active_map() {
        let profile = Profile::parse(
            r#"<profile device="*" desktopOnStart="true">
            <toggle><control id="button:0"/><control id="button:1"/></toggle>
            <shift control="button:2"/>
            <desktop><keyboard control="button:3"/></desktop>
            <shiftMap><keyboard control="button:4"/></shiftMap></profile>"#,
        )
        .unwrap();
        let mut engine = Engine::new(&profile);
        let mut output = Recording::default();
        let now = Instant::now();
        let mut down = [false; 5];
        down[3] = true;
        engine.update(&down, false, now, &mut output);
        assert_eq!(engine.keyboard_trigger(&down, false), None);
        down[3] = false;
        engine.update(&down, false, now, &mut output);
        down[3] = true;
        assert_eq!(engine.keyboard_trigger(&down, false), Some(3));
        assert_eq!(engine.keyboard_trigger(&down, true), None);
        down[2] = true;
        assert_eq!(engine.keyboard_trigger(&down, false), None);
        down[4] = true;
        assert_eq!(engine.keyboard_trigger(&down, true), Some(4));
        engine.reset(&mut output);
        assert_eq!(engine.keyboard_trigger(&down, false), None);
        assert!(engine.desktop_on);
    }

    #[test]
    fn shift_releases_desktop_holds_and_never_falls_through() {
        let profile = Profile::parse(r#"<profile device="*" desktopOnStart="true">
            <toggle><control id="button:0"/><control id="button:1"/></toggle>
            <shift control="button:2"/>
            <desktop><bind control="button:3" keys="Alt" mode="hold"/><bind control="button:4" keys="4" mode="tap"/></desktop>
            <shiftMap><bind control="button:5" keys="5" mode="tap"/></shiftMap></profile>"#).unwrap();
        let mut engine = Engine::new(&profile);
        let mut output = Recording::default();
        let mut down = [false; 6];
        let now = Instant::now();
        engine.update(&down, false, now, &mut output);
        down[3] = true;
        engine.update(&down, false, now, &mut output);
        down[2] = true;
        down[4] = true;
        assert!(engine.update(&down, false, now, &mut output).0);
        down[5] = true;
        engine.update(&down, true, now, &mut output);
        assert_eq!(
            output.0,
            [(0xa4, true), (0xa4, false), (53, true), (53, false)]
        );
        down[2] = false;
        engine.update(&down, false, now, &mut output);
        assert_eq!(output.0.len(), 4);
    }

    #[test]
    fn shortcut_waits_rearms_and_does_not_change_manual_state_in_games() {
        let profile = Profile::parse(
            r#"<profile device="*" desktopOnStart="true">
            <toggle><control id="button:0"/><control id="button:1"/></toggle></profile>"#,
        )
        .unwrap();
        let mut engine = Engine::new(&profile);
        let mut output = Recording::default();
        let now = Instant::now();
        let mut update = |down, suspended, ms| {
            engine.update(
                down,
                suspended,
                now + Duration::from_millis(ms),
                &mut output,
            )
        };
        update(&[false, false], false, 0);
        update(&[true, true], false, 10);
        assert_eq!(update(&[true, true], false, 1009), (true, false));
        assert_eq!(update(&[true, true], false, 1010), (false, true));
        update(&[false, true], false, 1200);
        assert_eq!(update(&[true, true], false, 3000), (false, false));
        update(&[false, false], true, 3100);
        update(&[true, true], true, 3200);
        assert_eq!(update(&[true, true], false, 4300), (false, false));
        update(&[false, false], false, 4500);
        update(&[true, true], false, 4600);
        assert_eq!(update(&[true, true], false, 5600), (true, true));
    }

    #[test]
    fn taps_combinations_clicks_once_and_releases_holds_on_reset() {
        let profile = Profile::parse(
            r#"<profile device="*" desktopOnStart="true">
            <toggle><control id="button:0"/><control id="button:1"/></toggle>
            <desktop><bind control="button:2" keys="Alt+Tab" mode="tap"/>
            <bind control="button:3" keys="Ctrl" mode="hold"/>
            <rightClick control="button:4"/></desktop></profile>"#,
        )
        .unwrap();
        let mut engine = Engine::new(&profile);
        let mut output = Recording::default();
        let now = Instant::now();
        engine.update(&[false; 5], false, now, &mut output);
        engine.update(&[false, false, true, true, true], false, now, &mut output);
        engine.update(&[false, false, true, true, true], false, now, &mut output);
        assert_eq!(output.1, [true]);
        engine.reset(&mut output);
        assert_eq!(
            output.0,
            [
                (0xa2, true),
                (0xa4, true),
                (9, true),
                (9, false),
                (0xa4, false),
                (0xa2, false)
            ]
        );
    }
}
