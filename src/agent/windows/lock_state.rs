use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct LockInput {
    pub(super) saw_lock_app: bool,
    since: Option<Instant>,
    pub(super) attempted: bool,
    pub(super) direct: bool,
}

impl LockInput {
    pub(super) fn requested(&mut self, locked: bool, xinput: bool, now: Instant) -> bool {
        if !locked {
            self.since = None;
            self.attempted = false;
            return false;
        }
        // Wait for LockApp on the first Winlogon hop. Some installations go straight to PIN.
        let elapsed = now.duration_since(*self.since.get_or_insert(now));
        self.direct
            || (xinput
                && !self.attempted
                && (self.saw_lock_app || elapsed >= Duration::from_secs(1)))
    }
}

#[test]
fn skip_transient_winlogon_before_lock_app() {
    let now = Instant::now();
    let mut mode = LockInput::default();
    assert!(!mode.requested(true, true, now));
    assert!(!mode.requested(true, true, now + Duration::from_millis(750)));
    assert!(!mode.requested(false, true, now));
    mode.saw_lock_app = true;
    assert!(mode.requested(true, true, now));
    assert!(!mode.requested(false, true, now));
}

pub(super) fn login_navigation(secure: bool, seen_default: bool, locked: bool) -> bool {
    secure && (!seen_default || locked)
}

// LockApp can lose foreground before the input desktop changes to Winlogon.
// This grace period only preserves filtering. It never authorizes output.
#[derive(Default)]
pub(super) struct LockAppTransition {
    last_active: Option<Instant>,
}

impl LockAppTransition {
    pub(super) fn retain(
        &mut self,
        now: Instant,
        eligible: bool,
        lock_app: bool,
        unavailable: bool,
    ) -> bool {
        if !eligible || (!lock_app && !unavailable) {
            self.last_active = None;
        } else if lock_app {
            self.last_active = Some(now);
        } else if let Some(last) = self.last_active {
            // Observed gaps were 33-40 ms. Never renew the deadline in the gap.
            if now.duration_since(last) < Duration::from_millis(150) {
                return true;
            }
            self.last_active = None;
        }
        false
    }
}

#[test]
fn filter_bridges_only_the_gap_after_active_lock_app() {
    let mut transition = LockAppTransition::default();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    assert!(!transition.retain(start, true, false, true));
    assert!(!transition.retain(start, true, true, false));
    for ms in [16, 33, 40, 80, 149] {
        assert!(transition.retain(at(ms), true, false, true));
    }
    assert!(!transition.retain(at(150), true, false, true));
    assert!(!transition.retain(at(151), true, false, true));
    // A recognized destination cancels the bridge, even if the emitter then fails.
    assert!(!transition.retain(at(200), true, true, false));
    assert!(!transition.retain(at(230), true, false, false));
    assert!(!transition.retain(at(240), true, false, true));
    // Layer off, unlock or disconnect must cancel immediately.
    assert!(!transition.retain(at(300), true, true, false));
    assert!(!transition.retain(at(310), false, false, true));
    assert!(!transition.retain(at(320), true, false, true));
    assert!(!transition.retain(at(330), false, true, false));
    assert!(!transition.retain(at(340), true, false, true));
}

pub(super) fn layer_filter(
    normal: bool,
    login: bool,
    lock_screen: bool,
    output_ready: bool,
    desktop: bool,
    layer: bool,
) -> bool {
    if lock_screen {
        // Both layers can dismiss the curtain before the PIN.
        desktop || layer
    } else {
        output_ready && ((normal && layer) || (login && (desktop || layer)))
    }
}

#[test]
fn default_filter_follows_layers_on_every_lock() {
    for initial in [false, true, true, false] {
        assert_eq!(
            layer_filter(false, false, true, false, initial, false),
            initial
        );
        assert!(layer_filter(false, false, true, false, initial, true)); // Shift only
        for desktop in [initial, !initial, initial] {
            assert_eq!(
                layer_filter(false, true, false, true, desktop, false),
                desktop
            );
            assert!(layer_filter(false, true, false, true, desktop, true)); // Shift
            assert!(!layer_filter(false, true, false, false, desktop, true));
        }
        assert!(!layer_filter(false, false, false, true, true, true)); // unrelated desktop
        assert!(!layer_filter(true, false, false, true, true, false)); // paused
        assert!(layer_filter(true, false, false, true, true, true));
    }
}

#[test]
fn login_navigation_covers_boot_and_lock_only() {
    assert!(login_navigation(true, false, false)); // first sign-in
    assert!(login_navigation(true, true, true)); // locked session
    assert!(!login_navigation(true, true, false)); // UAC or Ctrl+Alt+Del
    assert!(!login_navigation(false, true, true)); // LockApp
    assert!(!login_navigation(false, false, false));
}

pub(super) fn lock_candidate(secure: bool, seen_default: bool, session_locked: bool) -> bool {
    secure && seen_default && session_locked
}

#[test]
fn direct_input_only_during_confirmed_lock() {
    assert!(!lock_candidate(false, true, false)); // Desktop
    assert!(!lock_candidate(false, true, true)); // LockApp
    assert!(!lock_candidate(true, false, true)); // Before sign-in or new console agent
    assert!(!lock_candidate(true, true, false)); // UAC and Ctrl+Alt+Del
    assert!(lock_candidate(true, true, true));
    let now = Instant::now();
    let later = now + Duration::from_secs(1);
    let mut mode = LockInput::default();
    for _ in 0..2 {
        assert!(!mode.requested(true, true, now));
        assert!(!mode.requested(true, false, later));
        assert!(mode.requested(true, true, later));
        mode.direct = true;
        mode.attempted = true;
        assert!(mode.requested(true, false, later));
        assert!(!mode.requested(false, false, later));
        mode.direct = false;
        assert!(!mode.attempted && mode.since.is_none());
    }
}
