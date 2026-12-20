use crate::profile::{Action, MouseButton, Profile};
use std::time::{Duration, Instant};

pub trait Output {
    fn key(&mut self, key: u16, pressed: bool) -> bool;
    fn click(&mut self, button: MouseButton);
    fn release_pointer(&mut self) -> bool {
        true
    }
}

pub struct Engine {
    pub(crate) profile: Profile,
    pub desktop_on: bool,
    pub shift_on: bool,
    previous: Vec<bool>,
    initialized: bool,
    shortcut_latched: bool,
    shortcut_started: Option<Instant>,
    pending: Vec<Option<(bool, Instant)>>,
    holds: Vec<Option<bool>>,
    pressed: Vec<u16>,
    desired: Vec<u16>,
}

impl Engine {
    pub fn new(profile: &Profile) -> Self {
        Self {
            profile: profile.clone(),
            desktop_on: profile.desktop_on_start,
            shift_on: profile.shift_enabled,
            previous: vec![false; profile.controls.len()],
            initialized: false,
            shortcut_latched: false,
            shortcut_started: None,
            pending: vec![None; profile.controls.len()],
            holds: vec![None; profile.controls.len()],
            pressed: Vec::new(),
            desired: Vec::new(),
        }
    }

    // The old engine retains any unacknowledged key-up for the next cycle.
    pub fn replace(
        &mut self,
        mut next: Self,
        output: &mut impl Output,
        commit: impl FnOnce() -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        next.desktop_on = self.desktop_on;
        if self.profile.shift_enabled == next.profile.shift_enabled
            && !next.profile.shift.is_empty()
        {
            next.shift_on = self.shift_on;
        }
        if !self.release_inputs(output) {
            return Err("ERR_RELEASE");
        }
        commit()?;
        *self = next;
        Ok(())
    }

    pub fn shift_active(&self, down: &[bool]) -> bool {
        self.shift_on
            && !self.profile.shift.is_empty()
            && self.profile.shift.iter().all(|&index| down[index])
    }

    fn release_inputs(&mut self, output: &mut impl Output) -> bool {
        self.reset(output);
        output.release_pointer() && self.pressed.is_empty()
    }

    // At shutdown there is no next polling cycle to retry rejected releases.
    pub fn shutdown(&mut self, output: &mut impl Output) -> bool {
        for _ in 0..2 {
            if self.release_inputs(output) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        self.release_inputs(output)
    }

    pub fn reset(&mut self, output: &mut impl Output) {
        self.initialized = false;
        self.shortcut_started = None;
        self.pending.fill(None);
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
        let shift = self.shift_active(down);
        let map = if shift {
            &self.profile.shift_map
        } else if self.desktop_on && !suspended {
            &self.profile.desktop
        } else {
            return None;
        };
        down.iter().enumerate().position(|(index, active)| {
            let trigger = if self.profile.toggle.contains(&index) {
                !*active && self.pending[index].is_some_and(|(layer, _)| layer == shift)
            } else {
                *active && !self.previous[index]
            };
            trigger && matches!(map.get(&index), Some(Action::Keyboard))
        })
    }

    #[cfg(any(test, feature = "ipc-probe"))]
    pub fn update(
        &mut self,
        down: &[bool],
        suspended: bool,
        now: Instant,
        output: &mut impl Output,
    ) -> (bool, bool) {
        self.update_with_fullscreen(down, suspended, false, now, output)
    }

    pub fn update_with_fullscreen(
        &mut self,
        down: &[bool],
        suspended: bool,
        fullscreen_paused: bool,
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
        let chord = self.profile.toggle.iter().all(|&index| down[index]);
        if self.shortcut_latched || !chord {
            self.shortcut_started = None;
        } else if now.duration_since(*self.shortcut_started.get_or_insert(now))
            >= Duration::from_millis(self.profile.toggle_hold_ms)
        {
            self.desktop_on = fullscreen_paused || !self.desktop_on;
            self.shortcut_latched = true;
            changed = true;
        }

        let desktop = self.desktop_on && !suspended && (!fullscreen_paused || changed);
        let shift = self.shift_active(down);
        let map = if shift {
            Some(&self.profile.shift_map)
        } else if desktop {
            Some(&self.profile.desktop)
        } else {
            None
        };
        self.desired.clear();
        // Consume a complete chord immediately, including staggered releases.
        // A held action can start after a short grace period for the second button.
        for &index in &self.profile.toggle {
            if chord
                || map.is_none()
                || self.pending[index].is_some_and(|(layer, _)| layer != shift)
            {
                self.pending[index] = None;
                self.holds[index] = None;
            } else if down[index] && !self.previous[index] && !self.shortcut_latched {
                self.pending[index] = Some((shift, now));
            }
        }
        for (index, &active) in down.iter().enumerate() {
            if !active || map.is_none() || self.holds[index] != Some(shift) {
                self.holds[index] = None;
            }
            if active {
                if let Some(Action::Keys { keys, hold: true }) = map.and_then(|m| m.get(&index)) {
                    if self.profile.toggle.contains(&index) {
                        if self.pending[index].is_some_and(|(_, start)| {
                            now.duration_since(start) >= Duration::from_millis(150)
                        }) {
                            self.pending[index] = None;
                            self.holds[index] = Some(shift);
                        }
                    } else if !self.previous[index] {
                        self.holds[index] = Some(shift);
                    }
                    if self.holds[index].is_some() {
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
            let released_tap = !active && self.pending[index].take().is_some();
            if !released_tap
                && (!active || self.previous[index] || self.profile.toggle.contains(&index))
            {
                continue;
            }
            match map.and_then(|m| m.get(&index)) {
                Some(Action::Keys { keys, hold }) if !hold || released_tap => {
                    let held = self.desired.len();
                    append_unique(&mut self.desired, keys);
                    let pressed = apply(&mut self.pressed, &self.desired, output);
                    self.desired.truncate(held);
                    if !pressed || !apply(&mut self.pressed, &self.desired, output) {
                        self.reset(output);
                        return (desktop, changed);
                    }
                }
                Some(Action::Click { button }) => output.click(*button),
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
    struct Recording(Vec<(u16, bool)>, Vec<MouseButton>);
    impl Output for Recording {
        fn key(&mut self, key: u16, pressed: bool) -> bool {
            self.0.push((key, pressed));
            true
        }
        fn click(&mut self, button: MouseButton) {
            self.1.push(button);
        }
    }

    #[test]
    fn shutdown_retries_only_pending_inputs_and_stops_on_persistent_failure() {
        #[derive(Default)]
        struct Sink {
            keys: Vec<u16>,
            pointer_attempts: usize,
        }
        impl Output for Sink {
            fn key(&mut self, key: u16, pressed: bool) -> bool {
                assert!(!pressed);
                self.keys.push(key);
                key == 13 || self.keys.len() > 2
            }
            fn click(&mut self, _: MouseButton) {
                panic!()
            }
            fn release_pointer(&mut self) -> bool {
                self.pointer_attempts += 1;
                self.pointer_attempts == 2
            }
        }
        let profile = Profile::parse(include_str!("../../profiles/Base.json")).unwrap();
        let mut engine = Engine::new(&profile);
        engine.pressed = vec![17, 13];
        let mut sink = Sink::default();
        assert!(engine.shutdown(&mut sink));
        assert_eq!(sink.keys, [13, 17, 17]);
        assert_eq!(sink.pointer_attempts, 2);
        assert!(!engine.shutdown(&mut sink));
        assert_eq!(sink.pointer_attempts, 5);
        assert_eq!(sink.keys.len(), 3);
    }

    #[test]
    fn reload_waits_for_release_and_ignores_held_buttons() {
        #[derive(Default)]
        struct Sink {
            fail_key: bool,
            fail_mouse: bool,
            keys: Vec<(u16, bool)>,
        }
        impl Output for Sink {
            fn key(&mut self, key: u16, down: bool) -> bool {
                self.keys.push((key, down));
                down || !self.fail_key
            }
            fn click(&mut self, _: MouseButton) {
                panic!()
            }
            fn release_pointer(&mut self) -> bool {
                !self.fail_mouse
            }
        }
        let base = r#"{"version":1,"name":"Test","desktop":{"enabled":true,"toggle":["button:0","button:1"],"bindings":{"button:2":{"type":"keyboard","keys":["Enter"],"mode":"hold"}}},"shift":{"enabled":false,"bindings":{}}}"#;
        let mut engine = Engine::new(&Profile::parse(base).unwrap());
        let next = || {
            Engine::new(
                &Profile::parse(&base.replace("Enter", "Esc").replace("true", "false")).unwrap(),
            )
        };
        let mut output = Sink::default();
        let now = Instant::now();
        let held = [false, false, true];
        engine.update(&[false; 3], false, now, &mut output);
        engine.update(&held, false, now, &mut output);
        output.fail_key = true;
        assert_eq!(
            engine.replace(next(), &mut output, || panic!()),
            Err("ERR_RELEASE")
        );
        output.fail_key = false;
        output.fail_mouse = true;
        assert_eq!(
            engine.replace(next(), &mut output, || panic!()),
            Err("ERR_RELEASE")
        );
        assert_eq!(output.keys, [(13, true), (13, false), (13, false)]);
        output.fail_mouse = false;
        assert_eq!(
            engine.replace(next(), &mut output, || Err("ERR_SAVE")),
            Err("ERR_SAVE")
        );
        assert_eq!(engine.profile.source, base);
        engine.replace(next(), &mut output, || Ok(())).unwrap();
        assert!(engine.desktop_on);
        for _ in 0..3 {
            engine.update(&held, false, now, &mut output);
        }
        assert_eq!(output.keys.len(), 3);
        engine.update(&[false; 3], false, now, &mut output);
        engine.update(&held, false, now, &mut output);
        engine.desktop_on = false;
        engine
            .replace(
                Engine::new(&Profile::parse(base).unwrap()),
                &mut output,
                || Ok(()),
            )
            .unwrap();
        assert!(!engine.desktop_on);
        assert_eq!(&output.keys[3..], [(27, true), (27, false)]);
    }

    #[test]
    fn keyboard_uses_fresh_presses_in_the_active_map() {
        let profile = Profile::parse(
            r#"{"version":1,"name":"Test",
            "desktop":{"enabled":true,"toggle":["button:0","button:1"],"bindings":{"button:3":{"type":"onScreenKeyboard"}}},
            "shift":{"enabled":true,"modifier":"button:2","bindings":{"button:4":{"type":"onScreenKeyboard"}}}}"#,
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
    fn tray_shift_is_temporary_and_releases_held_keys() {
        let profile = Profile::parse(
            r#"{"version":1,"name":"Test",
            "desktop":{"enabled":false,"toggle":["button:0"],"bindings":{}},
            "shift":{"enabled":false,"modifier":"button:1","bindings":{
                "button:2":{"type":"keyboard","keys":["Enter"],"mode":"hold"}}}}"#,
        )
        .unwrap();
        let mut engine = Engine::new(&profile);
        let mut out = Recording::default();
        let now = Instant::now();
        let held = [false, true, true];
        assert!(!engine.shift_active(&held));
        engine.shift_on = true;
        engine.update(&[false; 3], false, now, &mut out);
        engine.update(&held, false, now, &mut out);
        engine.shift_on = false;
        engine.update(&held, false, now, &mut out);
        assert_eq!(out.0, [(13, true), (13, false)]);
        assert!(!engine.desktop_on);
        engine.shift_on = true;
        engine
            .replace(Engine::new(&profile), &mut out, || Ok(()))
            .unwrap();
        assert!(engine.shift_on);
        assert!(!Engine::new(&profile).shift_on);
        let mut changed = profile.clone();
        changed.shift_enabled = true;
        engine.shift_on = false;
        engine
            .replace(Engine::new(&changed), &mut out, || Ok(()))
            .unwrap();
        assert!(engine.shift_on);
        engine
            .replace(Engine::new(&profile), &mut out, || Ok(()))
            .unwrap();
        assert!(!engine.shift_on);
    }

    #[test]
    fn shift_releases_desktop_holds_and_never_falls_through() {
        let profile = Profile::parse(r#"{"version":1,"name":"Test",
            "desktop":{"enabled":true,"toggle":["button:0","button:1"],"bindings":{"button:3":{"type":"keyboard","keys":["Alt"],"mode":"hold"},"button:4":{"type":"keyboard","keys":["4"],"mode":"tap"}}},
            "shift":{"enabled":true,"modifier":"button:2","bindings":{"button:5":{"type":"keyboard","keys":["5"],"mode":"tap"}}}}"#).unwrap();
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
    fn game_pause_releases_desktop_keeps_shift_and_allows_manual_resume() {
        let profile = Profile::parse(r#"{"version":1,"name":"Game","pauseOnFullscreen":true,
            "desktop":{"enabled":true,"toggle":["button:0","button:1"],"bindings":{"button:3":{"type":"keyboard","keys":["Alt"],"mode":"hold"}}},
            "shift":{"enabled":true,"modifier":"button:2","bindings":{"button:4":{"type":"keyboard","keys":["5"],"mode":"tap"}}}}"#).unwrap();
        let mut engine = Engine::new(&profile);
        let mut out = Recording::default();
        let start = Instant::now();
        let mut down = [false; 5];
        engine.update_with_fullscreen(&down, false, false, start, &mut out);
        down[3] = true;
        assert!(
            engine
                .update_with_fullscreen(&down, false, false, start, &mut out)
                .0
        );
        assert!(
            !engine
                .update_with_fullscreen(&down, false, true, start, &mut out)
                .0
        );
        assert!(engine.desktop_on);
        assert!(
            engine
                .update_with_fullscreen(&down, false, false, start, &mut out)
                .0
        );
        assert_eq!(out.0, [(0xa4, true), (0xa4, false)]);
        down[2] = true;
        down[4] = true;
        assert!(
            !engine
                .update_with_fullscreen(&down, false, true, start, &mut out)
                .0
        );
        assert_eq!(out.0[2..], [(53, true), (53, false)]);
        let toggle = [true, true, false, false, false];
        engine.update_with_fullscreen(&toggle, false, true, start, &mut out);
        assert_eq!(
            engine.update_with_fullscreen(
                &toggle,
                false,
                true,
                start + Duration::from_millis(699),
                &mut out
            ),
            (false, false)
        );
        assert_eq!(
            engine.update_with_fullscreen(
                &toggle,
                false,
                true,
                start + Duration::from_millis(700),
                &mut out
            ),
            (true, true)
        );
        assert!(engine.desktop_on);
        engine.desktop_on = false;
        assert!(
            !engine
                .update_with_fullscreen(
                    &[false; 5],
                    false,
                    false,
                    start + Duration::from_secs(2),
                    &mut out
                )
                .0
        );
    }

    #[test]
    fn desktop_shortcuts_respect_hold_time_and_wait_for_release() {
        for (toggle, ms) in [
            ("[\"button:0\"]", 300),
            ("[\"button:0\",\"button:1\"]", 2000),
        ] {
            let profile = Profile::parse(&format!(
                r#"{{"version":1,"name":"Timing",
                "desktop":{{"enabled":true,"toggle":{toggle},"toggleHoldMs":{ms},"bindings":{{}}}},
                "shift":{{"enabled":false,"bindings":{{}}}}}}"#
            ))
            .unwrap();
            let mut engine = Engine::new(&profile);
            let mut output = Recording::default();
            let start = Instant::now();
            let mut step = |down, elapsed| {
                engine.update(
                    &vec![down; profile.controls.len()],
                    false,
                    start + Duration::from_millis(elapsed),
                    &mut output,
                )
            };
            step(false, 0);
            assert_eq!(step(true, 10), (true, false));
            assert_eq!(step(true, 9 + ms), (true, false));
            assert_eq!(step(true, 10 + ms), (false, true));
            assert_eq!(step(true, 20 + 2 * ms), (false, false));
            step(false, 21 + 2 * ms);
            step(true, 22 + 2 * ms);
            assert_eq!(step(true, 22 + 3 * ms), (true, true));
        }
    }

    #[test]
    fn shift_pair_requires_both_buttons_even_with_desktop_off() {
        let profile = Profile::parse(
            r#"{"version":1,"name":"Pair",
            "desktop":{"enabled":false,"toggle":["button:0"],"bindings":{}},
            "shift":{"enabled":true,"modifier":["button:1","button:2"],"bindings":{
                "button:3":{"type":"keyboard","keys":["Enter"],"mode":"hold"}}}}"#,
        )
        .unwrap();
        let mut engine = Engine::new(&profile);
        let mut out = Recording::default();
        for (a, b, key) in [
            (false, false, false),
            (true, false, true),
            (true, true, false),
            (true, true, true),
            (false, true, true),
            (false, false, false),
        ] {
            let down = [false, a, b, key];
            assert_eq!(engine.shift_active(&down), a && b);
            engine.update(&down, false, Instant::now(), &mut out);
        }
        assert_eq!(out.0, [(13, true), (13, false)]);
        for index in 1..4 {
            assert!(profile.control_is_needed(index, true));
            assert!(!profile.control_is_needed(index, false));
        }
    }

    #[test]
    fn shared_shortcut_buttons_only_emit_individual_actions_outside_chords() {
        let profile = Profile::parse(
            r#"{"version":1,"name":"Shared",
            "desktop":{"enabled":true,"toggle":["button:0","button:1"],"bindings":{
              "button:0":{"type":"keyboard","keys":["Home"],"mode":"hold"},
              "button:1":{"type":"mouse","button":"left"}}},
            "shift":{"enabled":true,"modifier":"button:2","bindings":{
              "button:0":{"type":"onScreenKeyboard"},
              "button:1":{"type":"keyboard","keys":["End"],"mode":"tap"}}}}"#,
        )
        .unwrap();
        let mut engine = Engine::new(&profile);
        let mut out = Recording::default();
        let now = Instant::now();
        let mut step = |mask: u8, ms| {
            let down = [mask & 1 != 0, mask & 2 != 0, mask & 4 != 0];
            let keyboard = engine.keyboard_trigger(&down, false);
            let (_, changed) =
                engine.update(&down, false, now + Duration::from_millis(ms), &mut out);
            (keyboard, changed)
        };
        step(0, 0);
        step(1, 10);
        step(0, 60);
        step(2, 70);
        step(0, 80);
        step(1, 100);
        step(3, 180);
        assert_eq!(step(3, 1180), (None, true));
        step(2, 1190);
        step(0, 1200);
        step(5, 1300);
        assert_eq!(step(4, 1350), (Some(0), false));
        step(6, 1400);
        step(4, 1450);
        step(5, 1500);
        assert_eq!(step(7, 1550), (None, false));
        assert_eq!(step(7, 2550), (None, true));
        assert_eq!(step(0, 2600), (None, false));
        step(1, 2700);
        step(1, 2860);
        step(1, 2900);
        step(0, 3000);
        assert_eq!(
            out.0,
            [
                (36, true),
                (36, false),
                (35, true),
                (35, false),
                (36, true),
                (36, false)
            ]
        );
        assert_eq!(out.1.len(), 1);
    }

    #[test]
    fn shortcut_waits_rearms_and_does_not_change_manual_state_in_games() {
        let profile = Profile::parse(
            r#"{"version":1,"name":"Test",
            "desktop":{"enabled":true,"toggle":["button:0","button:1"],"bindings":{}},
            "shift":{"enabled":false,"bindings":{}}}"#,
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
        assert_eq!(update(&[true, true], false, 709), (true, false));
        assert_eq!(update(&[true, true], false, 710), (false, true));
        update(&[false, true], false, 1200);
        assert_eq!(update(&[true, true], false, 3000), (false, false));
        update(&[false, false], true, 3100);
        update(&[true, true], true, 3200);
        assert_eq!(update(&[true, true], false, 4300), (false, false));
        update(&[false, false], false, 4500);
        update(&[true, true], false, 4600);
        assert_eq!(update(&[true, true], false, 5300), (true, true));
    }

    #[test]
    fn taps_combinations_clicks_once_and_releases_holds_on_reset() {
        let profile = Profile::parse(
            r#"{"version":1,"name":"Test",
            "desktop":{"enabled":true,"toggle":["button:0","button:1"],"bindings":{"button:2":{"type":"keyboard","keys":["Alt","Tab"],"mode":"tap"},"button:3":{"type":"keyboard","keys":["Ctrl"],"mode":"hold"},"button:4":{"type":"mouse","button":"right"}}},
            "shift":{"enabled":false,"bindings":{}}}"#,
        )
        .unwrap();
        let mut engine = Engine::new(&profile);
        let mut output = Recording::default();
        let now = Instant::now();
        engine.update(&[false; 5], false, now, &mut output);
        engine.update(&[false, false, true, true, true], false, now, &mut output);
        engine.update(&[false, false, true, true, true], false, now, &mut output);
        assert_eq!(output.1, [MouseButton::Right]);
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
