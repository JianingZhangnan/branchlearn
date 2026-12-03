//! Input classification without installing hooks or generating desktop input.
use std::{
    sync::{
        atomic::{AtomicU32, AtomicU64, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
pub enum MouseKind {
    Move,
    LeftDown,
    LeftUp,
    Wheel,
    OtherButton,
}
pub struct MouseEvent {
    pub kind: MouseKind,
    pub injected: bool,
    pub tag: usize,
    pub x: i32,
    pub y: i32,
}
/// Windows can forward injected input through a 32-bit compatibility path.
/// Generate a positive 31-bit tag at the source instead of accepting truncated
/// aliases of a larger tag in the observer. Full equality remains mandatory.
pub fn click_tag(request_prefix: u64) -> usize {
    ((request_prefix as u32 & 0x7fff_ffff) | 1) as usize
}
#[derive(Debug, PartialEq, Eq)]
pub enum Observation {
    Move { owned: bool },
    OwnedButton,
    Button,
    Wheel,
}
#[derive(Default)]
pub struct ActiveInput {
    first: AtomicU32,
    sequence: AtomicU64,
}
impl ActiveInput {
    fn record(&self, kind: u32) {
        self.sequence.fetch_add(1, Ordering::SeqCst);
        let _ = self
            .first
            .compare_exchange(0, kind, Ordering::SeqCst, Ordering::SeqCst);
    }
    pub fn mouse(&self, observation: &Observation) {
        match observation {
            Observation::Button => self.record(1),
            Observation::Wheel => self.record(2),
            Observation::Move { .. } | Observation::OwnedButton => (),
        }
    }
    pub fn keyboard(&self) {
        self.record(3);
    }
    pub fn kind(&self) -> u32 {
        self.first.load(Ordering::SeqCst)
    }
    pub fn sequence(&self) -> u64 {
        self.sequence.load(Ordering::SeqCst)
    }
    pub fn unchanged(&self, epoch: u64) -> bool {
        self.sequence() == epoch
    }
}
pub struct OwnedClick {
    x: i32,
    y: i32,
    started: Instant,
    remaining: u8,
}
impl OwnedClick {
    pub fn new(x: i32, y: i32, started: Instant) -> Self {
        Self {
            x,
            y,
            started,
            remaining: 2,
        }
    }
    pub fn complete(&self) -> bool {
        self.remaining == 0
    }
}

/// The same classifier used by the live callback. Lock holders perform only
/// memory operations, so contention never changes an owned event's identity.
#[allow(dead_code)] // Stable, side-effect-free QA entry point into the live classifier.
pub fn observe_mouse(
    own: &Mutex<Option<OwnedClick>>,
    tag: usize,
    event: MouseEvent,
    now: Instant,
) -> Observation {
    observe_mouse_detailed(own, tag, event, now).0
}

pub fn observe_mouse_detailed(
    own: &Mutex<Option<OwnedClick>>,
    tag: usize,
    event: MouseEvent,
    now: Instant,
) -> (Observation, &'static str) {
    let tagged = event.injected && event.tag == tag;
    if matches!(event.kind, MouseKind::Move) {
        return (Observation::Move { owned: tagged }, "none");
    }
    let mut reason = if !event.injected {
        "not-injected"
    } else if tagged {
        "state-unavailable"
    } else {
        "tag-mismatch"
    };
    let owned = tagged
        && own.lock().is_ok_and(|mut record| {
            let Some(click) = record.as_mut() else {
                reason = "unarmed";
                return false;
            };
            let ordered = matches!(
                (click.remaining, event.kind),
                (2, MouseKind::LeftDown) | (1, MouseKind::LeftUp)
            );
            if !ordered {
                reason = "sequence";
                return false;
            }
            if now
                .checked_duration_since(click.started)
                .is_none_or(|age| age > Duration::from_millis(500))
            {
                reason = "expired";
                return false;
            }
            if (i64::from(click.x) - i64::from(event.x)).abs() > 1
                || (i64::from(click.y) - i64::from(event.y)).abs() > 1
            {
                reason = "position";
                return false;
            }
            click.remaining -= 1;
            true
        });
    if owned {
        (Observation::OwnedButton, "none")
    } else if matches!(event.kind, MouseKind::Wheel) {
        (Observation::Wheel, reason)
    } else {
        (Observation::Button, reason)
    }
}
