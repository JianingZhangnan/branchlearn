//! Observe input kind without recording keys, text, or pointer coordinates.
//! Low-level callbacks run in this companion, never inside the AGY process.
use anyhow::{ensure, Context, Result};
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HINSTANCE, LPARAM, LRESULT, POINT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::WindowsAndMessaging::*,
};

#[path = "native_input_policy.rs"]
mod policy;
use policy::{ActiveInput, MouseEvent, MouseKind, Observation, OwnedClick};

pub const POLICY: &str = "pointer-motion-allowed-v1";
pub use policy::click_tag;
struct State {
    tag: usize,
    active: ActiveInput,
    moves: AtomicU64,
    own_moves: AtomicU64,
    own_buttons: AtomicU64,
    alive: AtomicBool,
    stop: AtomicBool,
    thread_id: AtomicU32,
    own: Mutex<Option<OwnedClick>>,
    first_rejected: Mutex<Option<serde_json::Value>>,
}
thread_local! {static INPUT:RefCell<Option<Arc<State>>>=const {RefCell::new(None)};}

unsafe extern "system" fn mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        INPUT.with(|slot| {
            let slot = slot.borrow();
            let Some(state) = slot.as_ref() else {
                return;
            };
            let message = wparam.0 as u32;
            let event = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            let kind = match message {
                WM_MOUSEMOVE | WM_NCMOUSEMOVE => MouseKind::Move,
                WM_LBUTTONDOWN => MouseKind::LeftDown,
                WM_LBUTTONUP => MouseKind::LeftUp,
                WM_MOUSEWHEEL | WM_MOUSEHWHEEL => MouseKind::Wheel,
                _ => MouseKind::OtherButton,
            };
            let (observed, reason) = policy::observe_mouse_detailed(
                &state.own,
                state.tag,
                MouseEvent {
                    kind,
                    injected: event.flags & LLMHF_INJECTED != 0,
                    tag: event.dwExtraInfo,
                    x: event.pt.x,
                    y: event.pt.y,
                },
                Instant::now(),
            );
            if let Observation::Move { owned } = observed {
                state.moves.fetch_add(1, Ordering::Relaxed);
                if owned {
                    state.own_moves.fetch_add(1, Ordering::Relaxed);
                }
                return;
            }
            let own = observed == Observation::OwnedButton;
            if own {
                state.own_buttons.fetch_add(1, Ordering::Relaxed);
            } else if let Ok(mut first) = state.first_rejected.lock() {
                if first.is_none() {
                    *first = Some(serde_json::json!({"ownershipRejection":reason,
                        "injected":event.flags & LLMHF_INJECTED != 0,
                        "tagMatches":event.dwExtraInfo == state.tag,
                        "event":match message {WM_LBUTTONDOWN=>"left-down",WM_LBUTTONUP=>"left-up",
                            WM_MOUSEWHEEL|WM_MOUSEHWHEEL=>"wheel",_=>"other-button"}}));
                }
            }
            state.active.mouse(&observed);
        });
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
unsafe extern "system" fn keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        INPUT.with(|slot| {
            if let Some(state) = slot.borrow().as_ref() {
                state.active.keyboard();
            }
        });
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
struct Hook(HHOOK);
impl Drop for Hook {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWindowsHookEx(self.0);
        }
    }
}

pub struct InputMonitor {
    state: Arc<State>,
    thread: Option<thread::JoinHandle<()>>,
}
impl InputMonitor {
    pub fn start(tag: usize) -> Result<Self> {
        let state = Arc::new(State {
            tag,
            active: ActiveInput::default(),
            moves: AtomicU64::new(0),
            own_moves: AtomicU64::new(0),
            own_buttons: AtomicU64::new(0),
            alive: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            thread_id: AtomicU32::new(0),
            own: Mutex::new(None),
            first_rejected: Mutex::new(None),
        });
        let worker_state = state.clone();
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = thread::spawn(move || {
            let setup = (|| -> Result<()> {
                let id = unsafe { GetCurrentThreadId() };
                let mut message = MSG::default();
                // Create the queue before publishing an ID used for shutdown.
                unsafe {
                    let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
                }
                worker_state.thread_id.store(id, Ordering::SeqCst);
                INPUT.with(|slot| *slot.borrow_mut() = Some(worker_state.clone()));
                let module = unsafe { GetModuleHandleW(None)? };
                let _mouse = Hook(unsafe {
                    SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), Some(HINSTANCE(module.0)), 0)?
                });
                let _keyboard = Hook(unsafe {
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), Some(HINSTANCE(module.0)), 0)?
                });
                worker_state.alive.store(true, Ordering::SeqCst);
                let _ = ready_tx.send(Ok(()));
                while !worker_state.stop.load(Ordering::SeqCst) {
                    let result = unsafe { GetMessageW(&mut message, None, 0, 0) }.0;
                    if result <= 0 {
                        break;
                    }
                    unsafe {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
                Ok(())
            })();
            worker_state.alive.store(false, Ordering::SeqCst);
            INPUT.with(|slot| *slot.borrow_mut() = None);
            if let Err(error) = setup {
                let _ = ready_tx.send(Err(error.to_string()));
            }
        });
        let monitor = Self {
            state,
            thread: Some(thread),
        };
        ready_rx
            .recv_timeout(Duration::from_secs(3))
            .context("input observer startup timed out")?
            .map_err(|error| anyhow::anyhow!("input observer unavailable: {error}"))?;
        Ok(monitor)
    }
    pub fn check(&self) -> Result<()> {
        ensure!(
            self.state.alive.load(Ordering::SeqCst),
            "input observer unavailable"
        );
        let kind = self.state.active.kind();
        ensure!(
            kind == 0,
            "navigation cancelled: {}",
            match kind {
                1 => "mouse button",
                2 => "mouse wheel",
                3 => "keyboard",
                _ => "active user input",
            }
        );
        Ok(())
    }
    pub fn sequence(&self) -> u64 {
        self.state.active.sequence()
    }
    pub fn restoration_epoch(&self) -> Result<u64> {
        let started = Instant::now();
        let mut epoch = self.sequence();
        let mut quiet = Instant::now();
        loop {
            ensure!(
                self.state.alive.load(Ordering::SeqCst),
                "input observer unavailable during restoration"
            );
            let latest = self.sequence();
            let held=(1..=254).any(|key|unsafe {windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(key)}<0);
            if latest != epoch || held {
                epoch = latest;
                quiet = Instant::now();
            }
            if !held
                && (self.state.active.kind() == 0 || quiet.elapsed() >= Duration::from_millis(120))
            {
                return Ok(epoch);
            }
            ensure!(
                started.elapsed() < Duration::from_secs(2),
                "active input continued during layout restoration"
            );
            thread::sleep(Duration::from_millis(20));
        }
    }
    pub fn check_epoch(&self, epoch: u64) -> Result<()> {
        ensure!(
            self.state.alive.load(Ordering::SeqCst),
            "input observer unavailable"
        );
        ensure!(
            self.state.active.unchanged(epoch),
            "layout restoration interrupted by new active input"
        );
        Ok(())
    }
    pub fn arm_click(&self, point: POINT, restoration: Option<u64>) -> Result<usize> {
        if let Some(epoch) = restoration {
            self.check_epoch(epoch)?;
        } else {
            self.check()?;
        }
        *self
            .state
            .own
            .lock()
            .map_err(|_| anyhow::anyhow!("input observer state unavailable"))? =
            Some(OwnedClick::new(point.x, point.y, Instant::now()));
        Ok(self.state.tag)
    }
    pub fn finish_click(&self, restoration: Option<u64>) -> Result<()> {
        let start = Instant::now();
        loop {
            if let Some(epoch) = restoration {
                self.check_epoch(epoch)?;
            } else {
                self.check()?;
            }
            let mut own = self
                .state
                .own
                .lock()
                .map_err(|_| anyhow::anyhow!("input observer state unavailable"))?;
            if own.as_ref().is_some_and(OwnedClick::complete) {
                *own = None;
                return Ok(());
            }
            ensure!(
                start.elapsed() < Duration::from_millis(400),
                "native click was not observed"
            );
            drop(own);
            thread::sleep(Duration::from_millis(5));
        }
    }
    pub fn snapshot(&self) -> serde_json::Value {
        let kind = self.state.active.kind();
        let moves = self.state.moves.load(Ordering::Relaxed);
        let own = self.state.own_moves.load(Ordering::Relaxed);
        serde_json::json!({"policy":POLICY,"pointerMoves":moves,"ownedPointerMoves":own,
            "externalPointerMoves":moves.saturating_sub(own),"ownedButtonEvents":self.state.own_buttons.load(Ordering::Relaxed),
            "firstRejectedMouseEvent":self.state.first_rejected.lock().ok().and_then(|first| first.clone()),
            "intervention":match kind {0=>"none",1=>"mouse-button",2=>"mouse-wheel",3=>"keyboard",_=>"unknown"}})
    }
}
impl Drop for InputMonitor {
    fn drop(&mut self) {
        self.state.stop.store(true, Ordering::SeqCst);
        let id = self.state.thread_id.load(Ordering::SeqCst);
        if id != 0 {
            unsafe {
                let _ = PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
