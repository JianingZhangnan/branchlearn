//! Pure live-classifier contracts. No hooks, windows, input injection or UI actions.
#[path = "../src/native_input_policy.rs"]
mod policy;

use policy::{
    click_tag, observe_mouse, ActiveInput, MouseEvent, MouseKind, Observation, OwnedClick,
};
use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

fn event(kind: MouseKind, injected: bool, tag: usize, x: i32, y: i32) -> MouseEvent {
    MouseEvent {
        kind,
        injected,
        tag,
        x,
        y,
    }
}

#[test]
fn request_tags_survive_dword_and_signed_compatibility_forwarding() {
    // A real failure exposed DWORD forwarding of a wider request tag.
    // Use invented values here. Generate a portable tag before sending, never accept
    // truncated aliases of an arbitrary wider tag in the classifier.
    for prefix in [0, u64::MAX, 0x1234_5678_9abc_def1, 0x8000_0000_8000_0000] {
        let tag = click_tag(prefix);
        assert!(tag > 0 && tag <= i32::MAX as usize);
        assert_eq!(u64::from(tag as u32) as usize, tag);
        assert_eq!((tag as i32) as usize, tag);
        let start = Instant::now();
        let own = Mutex::new(Some(OwnedClick::new(73, 91, start)));
        assert_eq!(
            observe_mouse(
                &own,
                tag,
                event(MouseKind::LeftDown, true, tag as u32 as usize, 73, 91),
                start
            ),
            Observation::OwnedButton
        );
    }
}

#[test]
fn ordinary_pointer_moves_never_change_active_input_epoch() {
    let now = Instant::now();
    let own = Mutex::new(None);
    let active = ActiveInput::default();
    for (injected, tag, expected_owned) in [(false, 0, false), (true, 0, false), (true, 19, true)] {
        let seen = observe_mouse(&own, 19, event(MouseKind::Move, injected, tag, 10, 20), now);
        assert_eq!(
            seen,
            Observation::Move {
                owned: expected_owned
            }
        );
        active.mouse(&seen);
    }
    assert_eq!(active.kind(), 0);
    assert!(active.unchanged(0));
}

#[test]
fn only_an_armed_injected_tagged_ordered_pair_is_owned() {
    let now = Instant::now();
    let own = Mutex::new(Some(OwnedClick::new(73, 91, now)));
    let active = ActiveInput::default();
    for kind in [MouseKind::LeftDown, MouseKind::LeftUp] {
        let seen = observe_mouse(&own, 19, event(kind, true, 19, 73, 91), now);
        assert_eq!(seen, Observation::OwnedButton);
        active.mouse(&seen);
    }
    assert!(own.lock().unwrap().as_ref().unwrap().complete());
    assert_eq!(active.kind(), 0);
    assert_eq!(active.sequence(), 0);
    assert_eq!(
        observe_mouse(&own, 19, event(MouseKind::LeftUp, true, 19, 73, 91), now),
        Observation::Button
    );
}

#[test]
fn wrong_tag_noninjected_unarmed_and_wrong_order_still_cancel() {
    let now = Instant::now();
    let own = Mutex::new(Some(OwnedClick::new(73, 91, now)));
    for e in [
        event(MouseKind::LeftDown, false, 19, 73, 91),
        event(MouseKind::LeftDown, true, 20, 73, 91),
        event(MouseKind::LeftUp, true, 19, 73, 91),
        event(MouseKind::OtherButton, true, 19, 73, 91),
    ] {
        assert_eq!(observe_mouse(&own, 19, e, now), Observation::Button);
    }
    assert_eq!(
        observe_mouse(
            &Mutex::new(None),
            19,
            event(MouseKind::LeftDown, true, 19, 73, 91),
            now
        ),
        Observation::Button
    );
    // Refused events never consume the armed pair.
    assert_eq!(
        observe_mouse(&own, 19, event(MouseKind::LeftDown, true, 19, 73, 91), now),
        Observation::OwnedButton
    );
}

#[test]
fn expiration_future_timestamps_and_coordinate_extremes_are_refused() {
    let start = Instant::now();
    for now in [
        start + Duration::from_millis(501),
        start - Duration::from_millis(1),
    ] {
        let own = Mutex::new(Some(OwnedClick::new(73, 91, start)));
        assert_eq!(
            observe_mouse(&own, 19, event(MouseKind::LeftDown, true, 19, 73, 91), now),
            Observation::Button
        );
    }
    for (expected, actual) in [(73, 75), (i32::MIN, i32::MAX)] {
        let own = Mutex::new(Some(OwnedClick::new(expected, 91, start)));
        assert_eq!(
            observe_mouse(
                &own,
                19,
                event(MouseKind::LeftDown, true, 19, actual, 91),
                start
            ),
            Observation::Button
        );
    }
    let own = Mutex::new(Some(OwnedClick::new(73, 91, start)));
    assert_eq!(
        observe_mouse(
            &own,
            19,
            event(MouseKind::LeftDown, true, 19, 74, 90),
            start + Duration::from_millis(500)
        ),
        Observation::OwnedButton
    );
}

#[test]
fn real_button_wheel_and_keyboard_cancel_stickily_and_advance_restore_epoch() {
    let own = Mutex::new(None);
    let start = Instant::now();
    let active = ActiveInput::default();
    active.mouse(&observe_mouse(
        &own,
        19,
        event(MouseKind::Wheel, true, 0, 0, 0),
        start,
    ));
    assert_eq!(active.kind(), 2);
    let epoch = active.sequence();
    active.mouse(&Observation::Move { owned: false });
    assert!(active.unchanged(epoch));
    active.keyboard();
    assert!(!active.unchanged(epoch));
    active.mouse(&Observation::Button);
    assert_eq!(active.kind(), 2);
    assert_eq!(active.sequence(), epoch + 2);
    let key_first = ActiveInput::default();
    key_first.keyboard();
    assert_eq!(key_first.kind(), 3);
    let button_first = ActiveInput::default();
    button_first.mouse(&Observation::Button);
    assert_eq!(button_first.kind(), 1);
}

#[test]
fn memory_lock_contention_never_relabels_an_owned_click_as_interference() {
    let now = Instant::now();
    let own = Arc::new(Mutex::new(Some(OwnedClick::new(73, 91, now))));
    let held = own.lock().unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let worker_own = own.clone();
    let worker_barrier = barrier.clone();
    let worker = std::thread::spawn(move || {
        worker_barrier.wait();
        observe_mouse(
            &worker_own,
            19,
            event(MouseKind::LeftDown, true, 19, 73, 91),
            now,
        )
    });
    barrier.wait();
    std::thread::sleep(Duration::from_millis(15));
    drop(held);
    assert_eq!(worker.join().unwrap(), Observation::OwnedButton);
}
