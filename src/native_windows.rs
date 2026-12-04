//! Windows UIA companion. This executable is separate from the Hook executable:
//! UIAutomation/COM are never loaded on the Stop path. No host/SDK mutation,
//! injected JS, keyboard shortcuts, composer writes, or left Sidebar actions.
use anyhow::{ensure, Context, Result};
#[path = "native_input.rs"]
mod native_input;
#[path = "native_picker_recovery.rs"]
mod native_picker_recovery;
#[path = "native_snapshot.rs"]
mod native_snapshot;
use branchlearn::navigation::{self, SourceTarget, TimelineMapping};
use native_input::InputMonitor;
pub use native_picker_recovery::recover_picker_owner;
use native_snapshot::Node;
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    io::{BufRead, Write},
    path::Path,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::{
    core::{BSTR, PCWSTR, PWSTR},
    Win32::{
        Foundation::{
            CloseHandle, FILETIME, HANDLE, HWND, LPARAM, POINT, RECT, WAIT_ABANDONED, WAIT_OBJECT_0,
        },
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
                COINIT_MULTITHREADED,
            },
            Threading::{
                CreateMutexW, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW,
                ReleaseMutex, WaitForSingleObject, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::{Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

fn emit(value: Value) -> Result<()> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{value}")?;
    out.flush()?;
    Ok(())
}
fn value(element: &IUIAutomationElement) -> String {
    unsafe { element.GetCurrentPropertyValue(UIA_ValueValuePropertyId) }
        .ok()
        .and_then(|v| BSTR::try_from(&v).ok())
        .map(|s| s.to_string())
        .unwrap_or_default()
}
fn name(element: &IUIAutomationElement) -> String {
    unsafe { element.CurrentName() }
        .map(|s| s.to_string())
        .unwrap_or_default()
}
fn rect(element: &IUIAutomationElement) -> Result<RECT> {
    Ok(unsafe { element.CurrentBoundingRectangle()? })
}
fn visible(element: &IUIAutomationElement) -> bool {
    (unsafe {
        element.CurrentIsOffscreen().is_ok_and(|x| !x.as_bool())
            && element.CurrentIsEnabled().is_ok_and(|x| x.as_bool())
    }) && rect(element).is_ok_and(|r| r.right > r.left && r.bottom > r.top)
}
fn box_json(r: RECT) -> Value {
    json!([r.left, r.top, r.right, r.bottom])
}
fn cid_from_url(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw).ok()?;
    if !["https", "http"].contains(&url.scheme())
        || !matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
    {
        return None;
    }
    let mut parts = url.path_segments()?;
    if parts.next()? != "c" {
        return None;
    }
    let cid = parts.next()?;
    if parts.any(|s| !s.is_empty())
        || cid.is_empty()
        || cid.len() > 200
        || !cid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return None;
    }
    Some(cid.into())
}

struct Apartment;
impl Apartment {
    fn new() -> Result<Self> {
        unsafe {
            // UIA, hit testing, and clicks share physical pixels in this helper.
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}
struct Process(HANDLE);
impl Drop for Process {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
struct Identity {
    hwnd: HWND,
    pid: u32,
    created: u64,
    process: Process,
}
struct WindowLease(HANDLE);
impl WindowLease {
    fn acquire(identity: &Identity) -> Result<Self> {
        let key = format!(
            "Local\\BranchLearn.NativeNavigation.{}.{}.{:x}",
            identity.pid, identity.created, identity.hwnd.0 as usize
        );
        let wide: Vec<u16> = key.encode_utf16().chain(Some(0)).collect();
        let handle = unsafe { CreateMutexW(None, false, PCWSTR(wide.as_ptr()))? };
        let outcome = unsafe { WaitForSingleObject(handle, 0) };
        if outcome != WAIT_OBJECT_0 {
            unsafe {
                if outcome == WAIT_ABANDONED {
                    let _ = ReleaseMutex(handle);
                }
                let _ = CloseHandle(handle);
            }
            anyhow::bail!("native window has another navigation owner or an interrupted owner");
        }
        Ok(Self(handle))
    }
}
impl Drop for WindowLease {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}
impl Identity {
    fn capture(hwnd: HWND) -> Result<Self> {
        ensure!(
            !hwnd.is_invalid() && unsafe { IsWindow(Some(hwnd)).as_bool() },
            "AGY window unavailable"
        );
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        let process =
            Process(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)? });
        let mut image = vec![0u16; 32768];
        let mut len = image.len() as u32;
        unsafe {
            QueryFullProcessImageNameW(
                process.0,
                PROCESS_NAME_WIN32,
                PWSTR(image.as_mut_ptr()),
                &mut len,
            )?;
        }
        let image = String::from_utf16_lossy(&image[..len as usize]);
        ensure!(
            Path::new(&image)
                .file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("Antigravity.exe")),
            "foreground window is not AGY"
        );
        let created = Self::creation(&process)?;
        Ok(Self {
            hwnd,
            pid,
            created,
            process,
        })
    }
    fn creation(process: &Process) -> Result<u64> {
        let (mut a, mut b, mut c, mut d) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        unsafe {
            GetProcessTimes(process.0, &mut a, &mut b, &mut c, &mut d)?;
        }
        Ok(((a.dwHighDateTime as u64) << 32) | a.dwLowDateTime as u64)
    }
    fn check(&self, foreground: bool) -> Result<()> {
        ensure!(
            unsafe { IsWindow(Some(self.hwnd)).as_bool() },
            "AGY window closed"
        );
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(self.hwnd, Some(&mut pid));
        }
        ensure!(
            pid == self.pid && Self::creation(&self.process)? == self.created,
            "AGY window identity changed"
        );
        if foreground {
            ensure!(
                unsafe { GetForegroundWindow() } == self.hwnd,
                "navigation cancelled: foreground window changed"
            );
        }
        Ok(())
    }
}
struct Uia {
    api: IUIAutomation,
    identity: Identity,
    observation: RefCell<Option<Observation>>,
}
struct Observation {
    cid: String,
    document: IUIAutomationElement,
    inputs: Option<Vec<IUIAutomationElement>>,
    elements: Option<Vec<IUIAutomationElement>>,
}
struct ObservationScope<'a>(&'a RefCell<Option<Observation>>);
impl Drop for ObservationScope<'_> {
    fn drop(&mut self) {
        self.0.borrow_mut().take();
    }
}
impl Uia {
    fn new(hwnd: HWND) -> Result<Self> {
        let identity = Identity::capture(hwnd)?;
        let api: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)? };
        let tuning: IUIAutomation2 = windows::core::Interface::cast(&api)?;
        unsafe {
            tuning.SetConnectionTimeout(1200)?;
            tuning.SetTransactionTimeout(1200)?;
        }
        Ok(Self {
            api,
            identity,
            observation: RefCell::new(None),
        })
    }
    fn renderer_windows(&self) -> Result<Vec<HWND>> {
        self.identity.check(false)?;
        unsafe extern "system" fn collect(hwnd: HWND, parameter: LPARAM) -> windows::core::BOOL {
            let windows = unsafe { &mut *(parameter.0 as *mut Vec<HWND>) };
            if windows.len() >= 128 {
                return false.into();
            }
            let mut class = [0u16; 128];
            let length = unsafe { GetClassNameW(hwnd, &mut class) };
            if String::from_utf16_lossy(&class[..length.max(0) as usize])
                .starts_with("Chrome_RenderWidgetHostHWND")
            {
                windows.push(hwnd);
            }
            true.into()
        }
        let mut renderers = vec![];
        unsafe {
            let _ = EnumChildWindows(
                Some(self.identity.hwnd),
                Some(collect),
                LPARAM(&mut renderers as *mut Vec<HWND> as isize),
            );
        }
        ensure!(renderers.len() < 128, "too many AGY renderer windows");
        Ok(renderers)
    }
    fn observe<T>(&self, cid: &str, read: impl FnOnce() -> Result<T>) -> Result<T> {
        self.with_document(cid, || {
            let inputs = self.inputs(cid)?;
            self.observation.borrow_mut().as_mut().unwrap().inputs =
                Some(inputs.into_iter().map(|(element, _)| element).collect());
            read()
        })
    }
    fn with_document<T>(&self, cid: &str, read: impl FnOnce() -> Result<T>) -> Result<T> {
        ensure!(
            self.observation.borrow().is_none(),
            "nested native observation"
        );
        let document = self.document(cid)?;
        *self.observation.borrow_mut() = Some(Observation {
            cid: cid.into(),
            document,
            inputs: None,
            elements: None,
        });
        let _scope = ObservationScope(&self.observation);
        // One coherent, freshly bound document/composer per sample. The scope
        // discards every proxy on success or error; the next sample reacquires.
        read()
    }
    fn root(&self) -> Result<IUIAutomationElement> {
        // Chromium may replace its accessibility provider during split reflow.
        // A proxy retained from before the layout change can stay permanently
        // unavailable. Reacquire from the SAME verified native window on every
        // observation; the existing bounded poll discards failed samples.
        self.identity.check(false)?;
        let result = unsafe { self.api.ElementFromHandle(self.identity.hwnd) }
            .context("reacquire bound AGY accessibility root");
        result
    }
    fn find(
        &self,
        parent: &IUIAutomationElement,
        property: UIA_PROPERTY_ID,
        wanted: impl Into<windows::Win32::System::Variant::VARIANT>,
    ) -> Result<Vec<IUIAutomationElement>> {
        let wanted = wanted.into();
        let condition = unsafe { self.api.CreatePropertyCondition(property, &wanted)? };
        let array = unsafe { parent.FindAll(TreeScope_Descendants, &condition) }
            .context("read fresh accessibility descendants")?;
        let len = unsafe { array.Length()? };
        ensure!(
            len <= 16000,
            "AGY accessibility tree exceeds navigation budget"
        );
        (0..len)
            .map(|i| Ok(unsafe { array.GetElement(i)? }))
            .collect()
    }
    fn named(
        &self,
        parent: &IUIAutomationElement,
        wanted: &str,
    ) -> Result<Vec<IUIAutomationElement>> {
        self.find(parent, UIA_NamePropertyId, wanted)
    }
    fn typed(
        &self,
        parent: &IUIAutomationElement,
        ty: UIA_CONTROLTYPE_ID,
    ) -> Result<Vec<IUIAutomationElement>> {
        self.find(parent, UIA_ControlTypePropertyId, ty.0)
    }
    fn document(&self, cid: &str) -> Result<IUIAutomationElement> {
        self.identity.check(false)?;
        if let Some(sample) = self.observation.borrow().as_ref() {
            ensure!(sample.cid == cid, "native observation conversation changed");
            return Ok(sample.document.clone());
        }
        let cache = unsafe { self.api.CreateCacheRequest()? };
        unsafe {
            cache.AddProperty(UIA_ControlTypePropertyId)?;
            cache.AddProperty(UIA_ValueValuePropertyId)?;
        }
        // Chromium can retire a window-root proxy after detaching a webview.
        // Resolve the currently displayed renderer fragments by hit testing,
        // then bind their nearest document without crossing an embedded view.
        let walker = unsafe { self.api.ControlViewWalker()? };
        let mut hit_docs = vec![];
        for renderer in self.renderer_windows()? {
            let mut bounds = RECT::default();
            unsafe {
                GetWindowRect(renderer, &mut bounds)?;
            }
            if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
                continue;
            }
            let point = POINT {
                x: bounds.left + (bounds.right - bounds.left) / 2,
                y: bounds.top + (bounds.bottom - bounds.top) / 2,
            };
            if unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) } != self.identity.hwnd {
                continue;
            }
            let Ok(mut current) = (unsafe { self.api.ElementFromPointBuildCache(point, &cache) })
            else {
                continue;
            };
            for _ in 0..90 {
                if unsafe { current.CachedControlType()? } == UIA_DocumentControlTypeId {
                    let property =
                        unsafe { current.GetCachedPropertyValue(UIA_ValueValuePropertyId)? };
                    let url = BSTR::try_from(&property)
                        .map(|s| s.to_string())
                        .unwrap_or_default();
                    if cid_from_url(&url).as_deref() == Some(cid) {
                        if !hit_docs.iter().any(|doc| {
                            unsafe { self.api.CompareElements(doc, &current) }
                                .is_ok_and(|same| same.as_bool())
                        }) {
                            hit_docs.push(current);
                        }
                    }
                    break;
                }
                match unsafe { walker.GetParentElementBuildCache(&current, &cache) } {
                    Ok(parent) => current = parent,
                    Err(_) => break,
                }
            }
        }
        ensure!(hit_docs.len() <= 1, "source conversation is ambiguous");
        if let Some(doc) = hit_docs.pop() {
            return Ok(doc);
        }
        let condition = unsafe { self.api.CreateTrueCondition()? };
        let mut stack = vec![(unsafe { self.root()?.BuildUpdatedCache(&cache)? }, 0usize)];
        let mut docs = vec![];
        let mut count = 0;
        while let Some((element, depth)) = stack.pop() {
            count += 1;
            ensure!(
                count <= 16000 && depth <= 90,
                "AGY document discovery exceeds budget"
            );
            if unsafe { element.CachedControlType()? } == UIA_DocumentControlTypeId {
                let property = unsafe { element.GetCachedPropertyValue(UIA_ValueValuePropertyId)? };
                let url = BSTR::try_from(&property)
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                if cid_from_url(&url).as_deref() == Some(cid) {
                    docs.push(element);
                }
                // Never descend into a web document while locating the host.
                // Hidden/reopening sidecar providers can block a whole-window
                // descendant query even when its target is the native document.
                continue;
            }
            let children =
                unsafe { element.FindAllBuildCache(TreeScope_Children, &condition, &cache) }
                    .context("read native document frontier")?;
            let length = unsafe { children.Length()? };
            ensure!(length <= 16000, "AGY document discovery exceeds budget");
            for index in (0..length).rev() {
                stack.push((unsafe { children.GetElement(index)? }, depth + 1));
            }
        }
        ensure!(
            docs.len() == 1,
            "waiting for the unique source conversation"
        );
        Ok(docs[0].clone())
    }
    fn button(&self, cid: &str, label: &str) -> Result<IUIAutomationElement> {
        let selected = self
            .optional_button(cid, label)?
            .with_context(|| format!("native {label} button is unavailable"))?;
        let actual = unsafe { selected.CurrentName()? }.to_string();
        let cached = unsafe { selected.CachedName()? }.to_string();
        ensure!(
            actual == cached
                && (parse_turn_label(label).is_some() || visible(&selected))
                && unsafe { selected.CurrentIsEnabled()? }.as_bool()
                && unsafe { selected.CurrentControlType()? } == UIA_ButtonControlTypeId,
            "native button identity changed during observation"
        );

        Ok(selected)
    }
    fn optional_button(&self, cid: &str, label: &str) -> Result<Option<IUIAutomationElement>> {
        let doc = self.document(cid)?;
        // AGY localizes pane controls, while native turn labels stay English.
        // Query exact aliases in the verified host document, never the Sidebar.
        let alias = match label {
            "Maximize Pane" => Some("最大化面板"),
            "Restore Pane" => Some("还原面板"),
            "Toggle Side Panel" => Some("切换侧面板"),
            _ => None,
        };
        let mut found = vec![];
        for element in native_snapshot_elements(self, &doc)? {
            if unsafe { element.CachedControlType()? } != UIA_ButtonControlTypeId {
                continue;
            }
            let name = unsafe { element.CachedName()? }.to_string();
            if name != label && alias.is_none_or(|alias| name != alias) {
                continue;
            }
            let bounds = unsafe { element.CachedBoundingRectangle()? };
            if (parse_turn_label(label).is_some()
                || !unsafe { element.CachedIsOffscreen()? }.as_bool())
                && unsafe { element.CachedIsEnabled()? }.as_bool()
                && bounds.right > bounds.left
                && bounds.bottom > bounds.top
            {
                found.push(element);
            }
        }
        ensure!(found.len() <= 1, "native {label} button is ambiguous");
        Ok(found.into_iter().next())
    }

    fn inputs(&self, cid: &str) -> Result<Vec<(IUIAutomationElement, String)>> {
        self.identity.check(false)?;
        if let Some(sample) = self.observation.borrow().as_ref() {
            ensure!(sample.cid == cid, "native observation conversation changed");
            if let Some(inputs) = &sample.inputs {
                // Share discovery, not values: re-read the SAME composer's
                // live value at the final draft check without another tree walk.
                return inputs.iter().cloned().map(Self::input_value).collect();
            }
        }
        let doc = self.document(cid)?;
        let mut inputs = vec![];
        for element in native_snapshot_elements(self, &doc)? {
            let kind = unsafe { element.CachedControlType()? };
            if (kind == UIA_ComboBoxControlTypeId || kind == UIA_EditControlTypeId)
                && unsafe { element.CachedName()? } == "Message input"
            {
                inputs.push(element);
            }
        }
        ensure!(
            inputs.len() == 1,
            "multiple or unavailable native conversation inputs"
        );
        // Resolve the live composer from this native-only snapshot, without a
        // second descendant search through a reopening sidecar document.
        let live = inputs.remove(0);
        let kind = unsafe { live.CurrentControlType()? };
        ensure!(
            unsafe { live.CurrentName()? } == "Message input"
                && (kind == UIA_EditControlTypeId || kind == UIA_ComboBoxControlTypeId),
            "native composer identity changed during observation"
        );
        let value = Self::input_value(live)?;
        Ok(vec![value])
    }

    fn input_value(e: IUIAutomationElement) -> Result<(IUIAutomationElement, String)> {
        // An unavailable provider is not an empty draft. Propagate staleness
        // so the entire observation is discarded and reacquired on retry.
        let property = unsafe { e.GetCurrentPropertyValue(UIA_ValueValuePropertyId) }
            .context("read native composer value")?;
        let v = BSTR::try_from(&property)
            .context("native composer value is unavailable")?
            .to_string();
        Ok((e, v))
    }
    fn invoke(&self, cid: &str, label: &str, guard: &mut Guard, restoring: bool) -> Result<String> {
        // Chromium can complete a pane toggle while its Invoke provider times
        // out during reflow. Use the existing hit-tested, tagged click for
        // layout controls; retain the native turn Invoke/receipt protocol.
        self.activate(
            cid,
            label,
            guard,
            restoring,
            matches!(
                label,
                "Maximize Pane" | "Restore Pane" | "Toggle Side Panel"
            ),
        )
    }
    fn click(&self, cid: &str, label: &str, guard: &mut Guard, restoring: bool) -> Result<String> {
        self.activate(cid, label, guard, restoring, true)
    }
    fn activate(
        &self,
        cid: &str,
        label: &str,
        guard: &mut Guard,
        restoring: bool,
        force_click: bool,
    ) -> Result<String> {
        self.identity.check(!restoring)?;
        if restoring {
            guard.restore_ready(self)?;
            guard.input.check_epoch(guard.restore_epoch)?;
        } else {
            guard.check(self)?;
        }
        let e = self.button(cid, label)?;
        // UIA actions work without taking composer focus or sending any key.
        if !force_click {
            if let Ok(pattern) =
                unsafe { e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) }
            {
                unsafe {
                    pattern
                        .Invoke()
                        .with_context(|| format!("invoke native {label}"))?;
                }
                return Ok("invoke".into());
            }

            if let Ok(pattern) = unsafe {
                e.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                    UIA_LegacyIAccessiblePatternId,
                )
            } {
                if unsafe { pattern.CurrentDefaultAction() }.is_ok_and(|s| !s.is_empty()) {
                    unsafe {
                        pattern.DoDefaultAction()?;
                    }
                    return Ok("legacy-default-action".into());
                }
            }
        }
        // Never click in a different/background window, even during rollback.
        self.identity.check(true)?;
        let restoration = restoring.then_some(guard.restore_epoch);
        if let Some(epoch) = restoration {
            guard.input.check_epoch(epoch)?;
        }
        let fresh = self.button(cid, label)?;
        ensure!(
            unsafe { self.api.CompareElements(&e, &fresh)?.as_bool() },
            "native button changed before click"
        );
        let r = rect(&fresh)?;
        let point = POINT {
            x: r.left + (r.right - r.left) / 2,
            y: r.top + (r.bottom - r.top) / 2,
        };
        ensure!(
            unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) } == self.identity.hwnd,
            "native button is covered by another window"
        );
        let hit = unsafe { self.api.ElementFromPoint(point)? };
        let walker = unsafe { self.api.ControlViewWalker()? };
        let mut hit = hit;
        let mut matches = false;
        for _ in 0..8 {
            if unsafe { self.api.CompareElements(&fresh, &hit)?.as_bool() } {
                matches = true;
                break;
            }
            match unsafe { walker.GetParentElement(&hit) } {
                Ok(p) => hit = p,
                Err(_) => break,
            }
        }
        ensure!(
            matches,
            "native button center does not resolve to its semantic identity"
        );
        ensure!(
            [VK_LBUTTON, VK_RBUTTON, VK_SHIFT, VK_CONTROL, VK_MENU]
                .iter()
                .all(|key| unsafe { GetAsyncKeyState(key.0 as i32) } >= 0),
            "navigation cancelled: user input in progress"
        );
        if !restoring {
            guard.check(self)?;
        }
        let mut before = POINT::default();
        unsafe {
            GetCursorPos(&mut before)?;
        }
        let tag = guard.input.arm_click(point, restoration)?;
        let (left, top, width, height) = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        ensure!(
            width > 1 && height > 1,
            "virtual desktop geometry unavailable"
        );
        let dx = ((2 * (point.x - left) as i64 + 1) * 65536 / (2 * width as i64)) as i32;
        let dy = ((2 * (point.y - top) as i64 + 1) * 65536 / (2 * height as i64)) as i32;
        // One atomic OS input batch binds the click to the validated point even
        // while the user is normally moving their pointer. No keyboard events.
        let inputs = [
            MOUSE_EVENT_FLAGS(0),
            MOUSEEVENTF_LEFTDOWN,
            MOUSEEVENTF_LEFTUP,
        ]
        .map(|flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    dwFlags: flags
                        | MOUSEEVENTF_MOVE
                        | MOUSEEVENTF_ABSOLUTE
                        | MOUSEEVENTF_VIRTUALDESK,
                    dwExtraInfo: tag,
                    ..Default::default()
                },
            },
        });
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        ensure!(sent == 3, "native semantic click was rejected");
        guard.input.finish_click(restoration)?;
        let mut after = POINT::default();
        unsafe {
            GetCursorPos(&mut after)?;
        }
        if (after.x as i64 - point.x as i64).abs() <= 1
            && (after.y as i64 - point.y as i64).abs() <= 1
        {
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: ((2 * (before.x - left) as i64 + 1) * 65536 / (2 * width as i64))
                            as i32,
                        dy: ((2 * (before.y - top) as i64 + 1) * 65536 / (2 * height as i64))
                            as i32,
                        dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                        dwExtraInfo: tag,
                        ..Default::default()
                    },
                },
            };
            ensure!(
                unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) } == 1,
                "pointer restoration was rejected"
            );
        }

        Ok("verified-element-center".into())
    }
}
struct Guard {
    input: InputMonitor,
    restore_epoch: u64,
    started: Instant,
    cancel: mpsc::Receiver<()>,
    cancelled: bool,
    request: String,
    restore_deadline: Option<Instant>,
    restore_until_epoch: Option<u64>,
    source_observations: Vec<Value>,
}
impl Guard {
    fn new(request: &str) -> Result<Self> {
        let (tx, cancel) = mpsc::channel();
        std::thread::spawn(move || {
            // EOF (sidecar crash/exit) also cancels and lets the helper restore.
            let mut line = String::new();
            let _ = std::io::stdin().lock().read_line(&mut line);
            let _ = tx.send(());
        });
        Ok(Self {
            input: InputMonitor::start(native_input::click_tag(u64::from_str_radix(
                &request[..16],
                16,
            )?))?,
            restore_epoch: 0,
            started: Instant::now(),
            cancel,
            cancelled: false,
            request: request.into(),
            restore_deadline: None,
            restore_until_epoch: None,
            source_observations: vec![],
        })
    }
    fn check(&mut self, uia: &Uia) -> Result<()> {
        if self.cancel.try_recv().is_ok() {
            self.cancelled = true;
        }
        ensure!(!self.cancelled, "navigation cancelled");
        ensure!(
            self.started.elapsed() < Duration::from_secs(24),
            "native navigation timed out"
        );
        uia.identity.check(true)?;
        self.input.check()?;
        Ok(())
    }
    fn pause(&mut self, uia: &Uia) -> Result<()> {
        self.check(uia)?;
        std::thread::sleep(Duration::from_millis(80));
        self.check(uia)
    }
    fn restore_ready(&mut self, uia: &Uia) -> Result<()> {
        uia.identity.check(false)?;
        if unsafe { GetForegroundWindow() } == uia.identity.hwnd {
            return Ok(());
        }
        // Navigation has ended. Cleanup may wait for its SAME owner window,
        // never raising it or sending input to a different foreground app.
        self.cancelled = true;
        let deadline = *self
            .restore_deadline
            .get_or_insert_with(|| Instant::now() + Duration::from_secs(60));
        let until = match self.restore_until_epoch {
            Some(until) => until,
            None => {
                let until =
                    SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64 + 60000;
                self.restore_until_epoch = Some(until);
                until
            }
        };
        let _ = emit(json!({"state":"progress","requestId":self.request,
            "phase":"restore-layout-await-foreground","restoreUntilEpochMs":until}));
        while unsafe { GetForegroundWindow() } != uia.identity.hwnd {
            uia.identity.check(false)?;
            ensure!(
                Instant::now() < deadline,
                "original AGY window did not return before layout restoration deadline"
            );
            std::thread::sleep(Duration::from_millis(80));
        }
        uia.identity.check(true)?;
        // Input used in the other application remains delivered. After return,
        // require released keys/buttons and a fresh quiet epoch before cleanup.
        self.restore_epoch = self.input.restoration_epoch()?;
        let _ = emit(json!({"state":"progress","requestId":self.request,"phase":"restore-layout"}));
        Ok(())
    }
}
fn wait<T>(uia: &Uia, guard: &mut Guard, seconds: u64, f: impl FnMut() -> Result<T>) -> Result<T> {
    wait_for(uia, guard, Duration::from_secs(seconds), f)
}
fn wait_for<T>(
    uia: &Uia,
    guard: &mut Guard,
    duration: Duration,
    mut f: impl FnMut() -> Result<T>,
) -> Result<T> {
    let start = Instant::now();
    let mut last = None;
    while start.elapsed() < duration {
        guard.check(uia)?;
        let observation = f();
        guard.check(uia)?;
        match observation {
            Ok(v) => return Ok(v),
            Err(e) => last = Some(e),
        }
        guard.pause(uia)?;
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("native navigation timed out")))
}

fn cached_visible(e: &IUIAutomationElement) -> bool {
    unsafe { e.CachedIsOffscreen() }.is_ok_and(|off| !off.as_bool())
        && unsafe { e.CachedIsEnabled() }.is_ok_and(|on| on.as_bool())
        && unsafe { e.CachedBoundingRectangle() }
            .is_ok_and(|r| r.right > r.left && r.bottom > r.top)
}
fn cached_in_rail(element: &IUIAutomationElement) -> bool {
    let mut current = element.clone();
    for _ in 0..90 {
        if unsafe { current.CachedName() }.is_ok_and(|name| name == "Conversation turns") {
            return true;
        }
        match unsafe { current.GetCachedParent() } {
            Ok(parent) => current = parent,
            Err(_) => return false,
        }
    }
    false
}
fn turn_mapping(uia: &Uia, cid: &str, target: &SourceTarget) -> Result<(TimelineMapping, String)> {
    let doc = uia.document(cid)?;
    let elements = native_snapshot_elements(uia, &doc)?;
    let rails: Vec<_> = elements
        .iter()
        .filter(|e| unsafe { e.CachedName() }.is_ok_and(|name| name == "Conversation turns"))
        .collect();
    ensure!(
        rails.len() == 1,
        "native timeline is hidden or multiple conversation panes are present"
    );
    let turns: Vec<_> = elements
        .iter()
        .filter(|e| unsafe { e.CachedControlType() }.ok() == Some(UIA_ButtonControlTypeId))
        .filter(|e| {
            unsafe { e.CachedName() }
                .is_ok_and(|name| parse_turn_label(&name.to_string()).is_some())
        })
        .filter(|e| cached_in_rail(e))
        .cloned()
        .collect();
    let mut totals = std::collections::BTreeSet::new();
    for e in &turns {
        let n = unsafe { e.CachedName()? }.to_string();
        if let Some((_, total)) = parse_turn_label(&n) {
            totals.insert(total);
        }
    }
    ensure!(
        totals.len() == 1,
        "native timeline count is unavailable or inconsistent"
    );
    let total = *totals.first().unwrap();
    let choices: Vec<_> = target
        .timeline_mappings
        .iter()
        .filter(|m| m.total == total)
        .collect();
    ensure!(
        choices.len() == 1,
        "native timeline does not match verified source transcript"
    );
    let mapping = choices[0].clone();
    let label = format!("Turn {} of {}", mapping.ordinal, mapping.total);
    // Must be a dot inside this specific native rail, never a chapter card or
    // a same-named element supplied by the sidecar.
    let selected: Vec<_> = turns
        .iter()
        .filter(|e| unsafe { e.CachedName() }.is_ok_and(|name| name == label))
        .collect();
    ensure!(
        selected.len() == 1,
        "target native turn is collapsed or unavailable"
    );
    Ok((mapping, label))
}
fn parse_turn_label(label: &str) -> Option<(usize, usize)> {
    let (a, b) = label.strip_prefix("Turn ")?.split_once(" of ")?;
    let (a, b) = (a.parse::<usize>().ok()?, b.parse::<usize>().ok()?);
    (a > 0 && a <= b).then_some((a, b))
}
fn target_current(uia: &Uia, cid: &str, label: &str) -> Result<bool> {
    let element = uia.button(cid, label)?;
    let properties = unsafe { element.CurrentAriaProperties()? }.to_string();
    if properties
        .split(';')
        .filter_map(|p| p.split_once('='))
        .any(|(key, value)| key.trim() == "current" && value.trim() == "true")
    {
        return Ok(true);
    }
    Ok(unsafe {
        element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
    }
    .is_ok_and(|p| unsafe { p.CurrentIsSelected() }.is_ok_and(|v| v.as_bool())))
}

// Native N() announces this exact string only after historical page resolution,
// scrollIntoView, and native highlight. Subscribe BEFORE invocation: an old
// announcement or a dot's aria-current can never qualify as completion.
#[windows::core::implement(IUIAutomationEventHandler)]
struct LiveHandler {
    messages: Arc<Mutex<Vec<String>>>,
    expected: Arc<Mutex<String>>,
}
impl IUIAutomationEventHandler_Impl for LiveHandler_Impl {
    fn HandleAutomationEvent(
        &self,
        sender: windows::core::Ref<'_, IUIAutomationElement>,
        _: UIA_EVENT_ID,
    ) -> windows::core::Result<()> {
        if let Some(sender) = sender.as_ref() {
            let expected = self.expected.lock().map(|s| s.clone()).unwrap_or_default();
            if expected.is_empty() {
                return Ok(());
            }
            let mut text = unsafe { sender.CachedName()? }.to_string();
            // Chromium can emit on an unnamed aria-live container; its Text
            // child, rather than the container Name, carries the announcement.
            if text != expected {
                if let Ok(children) = unsafe { sender.GetCachedChildren() } {
                    let count = unsafe { children.Length()? };
                    if count <= 8
                        && (0..count).any(|i| {
                            unsafe { children.GetElement(i) }.is_ok_and(|e| {
                                unsafe { e.CachedName() }.is_ok_and(|name| name == expected)
                                    && unsafe { e.CachedControlType() }.ok()
                                        != Some(UIA_ButtonControlTypeId)
                            })
                        })
                    {
                        text = expected.clone();
                    }
                }
            }
            if text == expected && unsafe { sender.CachedControlType()? } != UIA_ButtonControlTypeId
            {
                if let Ok(mut messages) = self.messages.lock() {
                    if messages.len() < 16 {
                        messages.push(text);
                    }
                }
            }
        }
        Ok(())
    }
}
struct LiveObserver {
    api: IUIAutomation,
    doc: IUIAutomationElement,
    handler: IUIAutomationEventHandler,
    messages: Arc<Mutex<Vec<String>>>,
    expected: Arc<Mutex<String>>,
}
impl LiveObserver {
    fn new(uia: &Uia, cid: &str, label: &str) -> Result<Self> {
        let doc = uia.document(cid)?;
        let messages = Arc::new(Mutex::new(vec![]));
        let expected = Arc::new(Mutex::new(label.to_owned()));
        let handler: IUIAutomationEventHandler = LiveHandler {
            messages: messages.clone(),
            expected: expected.clone(),
        }
        .into();
        let cache = unsafe { uia.api.CreateCacheRequest()? };
        unsafe {
            cache.SetTreeScope(TreeScope(TreeScope_Element.0 | TreeScope_Children.0))?;
            cache.SetAutomationElementMode(AutomationElementMode_None)?;
            cache.AddProperty(UIA_NamePropertyId)?;
            cache.AddProperty(UIA_ControlTypePropertyId)?;
            uia.api.AddAutomationEventHandler(
                UIA_LiveRegionChangedEventId,
                &doc,
                TreeScope_Subtree,
                &cache,
                &handler,
            )?;
        }
        Ok(Self {
            api: uia.api.clone(),
            doc,
            handler,
            messages,
            expected,
        })
    }
    fn arm(&self, label: &str) -> Result<()> {
        *self
            .expected
            .lock()
            .map_err(|_| anyhow::anyhow!("native event monitor unavailable"))? = label.to_owned();
        self.messages
            .lock()
            .map_err(|_| anyhow::anyhow!("native event monitor unavailable"))?
            .clear();
        Ok(())
    }
    fn saw(&self, label: &str) -> bool {
        self.messages
            .lock()
            .is_ok_and(|v| v.iter().any(|m| m == label))
    }
}
impl Drop for LiveObserver {
    fn drop(&mut self) {
        unsafe {
            let _ = self.api.RemoveAutomationEventHandler(
                UIA_LiveRegionChangedEventId,
                &self.doc,
                &self.handler,
            );
        }
    }
}
#[derive(Clone)]
struct SourceProof {
    rect: RECT,
    exact_user_bubble: bool,
    at_native_start: bool,
}
fn exact_text(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    text.nfkc()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn near_native_start(uia: &Uia, element: &IUIAutomationElement, r: RECT) -> bool {
    let mut current = element.clone();
    for _ in 0..80 {
        if unsafe { current.GetCachedPropertyValue(UIA_ScrollVerticallyScrollablePropertyId) }
            .is_ok_and(|value| bool::try_from(&value).unwrap_or(false))
        {
            if let Ok(viewport) = unsafe { current.CachedBoundingRectangle() } {
                let distance = r.top - viewport.top;
                // Native N places the section 16 CSS px from the top;
                // user-bubble padding fits within this 96 CSS px band.
                let band = unsafe { GetDpiForWindow(uia.identity.hwnd) }.max(96) as i32;
                return distance >= 0
                    && distance <= band.min((viewport.bottom - viewport.top) / 3)
                    && r.bottom <= viewport.bottom;
            }
        }
        match unsafe { current.GetCachedParent() } {
            Ok(parent) => current = parent,
            Err(_) => break,
        }
    }
    false
}
fn native_snapshot_elements(
    uia: &Uia,
    doc: &IUIAutomationElement,
) -> Result<Vec<IUIAutomationElement>> {
    if let Some(elements) = uia
        .observation
        .borrow()
        .as_ref()
        .and_then(|sample| sample.elements.as_ref())
    {
        return Ok(elements.clone());
    }
    let make_cache = |scope| -> Result<IUIAutomationCacheRequest> {
        let cache = unsafe { uia.api.CreateCacheRequest()? };
        unsafe {
            cache.SetTreeScope(scope)?;
            cache.SetAutomationElementMode(AutomationElementMode_Full)?;
            cache.AddProperty(UIA_ControlTypePropertyId)?;
            cache.AddProperty(UIA_NamePropertyId)?;
            cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
            cache.AddProperty(UIA_IsOffscreenPropertyId)?;
            cache.AddProperty(UIA_IsEnabledPropertyId)?;
            cache.AddProperty(UIA_AriaRolePropertyId)?;
            cache.AddProperty(UIA_ScrollVerticallyScrollablePropertyId)?;
        }
        Ok(cache)
    };
    let shallow = make_cache(TreeScope(TreeScope_Element.0 | TreeScope_Children.0))?;
    let subtree = make_cache(TreeScope_Subtree)?;
    let root = unsafe { doc.BuildUpdatedCache(&shallow)? };
    let mut stack = vec![(root, 0usize)];
    let mut elements = vec![];
    let mut count = 0;
    while let Some((node, depth)) = stack.pop() {
        count += 1;
        ensure!(
            count <= 16000 && depth <= 90,
            "native snapshot exceeds observation budget"
        );
        let wrapped = CachedNode(node.clone());
        let kind = wrapped.kind()?;
        if depth > 0 && kind == native_snapshot::Kind::Document {
            continue;
        }
        let scrollable =
            unsafe { node.GetCachedPropertyValue(UIA_ScrollVerticallyScrollablePropertyId) }
                .is_ok_and(|value| bool::try_from(&value).unwrap_or(false));
        if scrollable || kind == native_snapshot::Kind::Rail {
            // Native scroll lanes and the rail have no embedded webview.
            // Never fetch a whole host subtree across a detached sidecar.
            let root = unsafe { node.BuildUpdatedCache(&subtree)? };
            elements.extend(
                native_snapshot::source_elements(CachedNode(root))?
                    .into_iter()
                    .map(|node| node.0),
            );
        } else {
            if matches!(
                kind,
                native_snapshot::Kind::Text
                    | native_snapshot::Kind::Button
                    | native_snapshot::Kind::Editable
            ) {
                elements.push(node.clone());
            }
            if kind == native_snapshot::Kind::Editable || kind == native_snapshot::Kind::Text {
                continue;
            }
            let fresh = unsafe { node.BuildUpdatedCache(&shallow)? };
            let children = CachedNode(fresh).children()?;
            stack.extend(children.into_iter().rev().map(|child| (child.0, depth + 1)));
        }
        ensure!(
            elements.len() + stack.len() <= 16000,
            "native snapshot exceeds observation budget"
        );
    }
    if let Some(sample) = uia.observation.borrow_mut().as_mut() {
        sample.elements = Some(elements.clone());
    }
    Ok(elements)
}
#[derive(Clone)]
struct CachedNode(IUIAutomationElement);
impl native_snapshot::Node for CachedNode {
    fn kind(&self) -> Result<native_snapshot::Kind> {
        use native_snapshot::Kind;
        let kind = unsafe { self.0.CachedControlType()? };
        Ok(if kind == UIA_DocumentControlTypeId {
            Kind::Document
        } else if kind == UIA_EditControlTypeId || kind == UIA_ComboBoxControlTypeId {
            Kind::Editable
        } else if unsafe { self.0.CachedName()? } == "Conversation turns" {
            Kind::Rail
        } else if kind == UIA_TextControlTypeId {
            Kind::Text
        } else if kind == UIA_ButtonControlTypeId {
            Kind::Button
        } else {
            Kind::Other
        })
    }
    fn children(&self) -> Result<Vec<Self>> {
        // UIA succeeds with a null array for a leaf. Do not swallow a real
        // provider/cache error, which could hide an assistant-message boundary.
        let mut children = std::ptr::null_mut();
        unsafe {
            (windows::core::Interface::vtable(&self.0).GetCachedChildren)(
                windows::core::Interface::as_raw(&self.0),
                &mut children,
            )
            .ok()?;
        }
        if children.is_null() {
            return Ok(vec![]);
        }
        let children: IUIAutomationElementArray =
            unsafe { windows::core::Interface::from_raw(children) };
        let count = unsafe { children.Length()? };
        ensure!(
            (0..=16000).contains(&count),
            "native text exceeds observation budget"
        );
        (0..count)
            .map(|index| Ok(Self(unsafe { children.GetElement(index)? })))
            .collect()
    }
}
fn load_older_messages(uia: &Uia, guard: &mut Guard, cid: &str, draft: &str) -> Result<bool> {
    let candidate = uia.observe(cid, || {
        let doc = uia.document(cid)?;
        let mut found = vec![];
        for element in native_snapshot_elements(uia, &doc)? {
            if unsafe { element.CachedControlType()? } != UIA_ButtonControlTypeId {
                continue;
            }
            let name = unsafe { element.CachedName()? }.to_string();
            if native_snapshot::older_message_counts(&name).is_some() {
                found.push((element, name));
            }
        }
        ensure!(
            found.len() <= 1,
            "native older-message control is ambiguous"
        );
        Ok(found.pop())
    })?;
    let Some((element, label)) = candidate else {
        return Ok(false);
    };
    guard.check(uia)?;
    ensure!(
        uia.inputs(cid)?[0].1 == draft,
        "composer changed before loading native history"
    );
    ensure!(
        unsafe { element.CurrentName()? } == label
            && unsafe { element.CurrentIsEnabled()? }.as_bool(),
        "native history control changed"
    );
    let pattern =
        unsafe { element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)? };
    match unsafe { pattern.Invoke() } {
        Err(error) if error.code().0 == UIA_E_TIMEOUT as i32 => (),
        result => result.context("load older native messages")?,
    }
    // Invoke can time out after AGY has queued the page load. Certify actual
    // increased native record counts, never the action return or a temporary
    // disappearance of the pager while it is still loading.
    wait(uia, guard, 3, || {
        uia.observe(cid, || {
            let doc = uia.document(cid)?;
            ensure!(
                native_snapshot_elements(uia, &doc)?.iter().any(|e| unsafe {
                    e.CachedControlType()
                }
                .ok()
                    == Some(UIA_ButtonControlTypeId)
                    && unsafe { e.CachedName() }.is_ok_and(|name| {
                        native_snapshot::history_advanced(&label, &name.to_string())
                    })),
                "waiting for native historical messages"
            );
            Ok(())
        })
    })?;
    Ok(true)
}
fn scroll_to_unique_question(
    uia: &Uia,
    guard: &mut Guard,
    cid: &str,
    question: &str,
    draft: &str,
) -> Result<bool> {
    for _ in 0..80 {
        guard.check(uia)?;
        let candidate = uia.observe(cid, || {
            ensure!(
                uia.inputs(cid)?[0].1 == draft,
                "composer changed while locating native question"
            );
            source_question_element(uia, cid, question)
        })?;
        if let Some(element) = candidate {
            if let Ok(pattern) = unsafe {
                element
                    .GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId)
            } {
                guard.check(uia)?;
                ensure!(
                    exact_text(&unsafe { element.CurrentName()? }.to_string())
                        == exact_text(question),
                    "native source question changed before scrolling"
                );
                ensure!(
                    uia.inputs(cid)?[0].1 == draft,
                    "composer changed before native scroll"
                );
                match unsafe { pattern.ScrollIntoView() } {
                    Err(error) if error.code().0 == UIA_E_TIMEOUT as i32 => (),
                    result => result.context("scroll to complete native question")?,
                }
                // The caller still requires actual complete visible source
                // text and consecutive stable samples before any success.
                return Ok(true);
            }
        }
        // AGY initially exposes only its latest 32 source records. Use its
        // own native control to materialize older messages while
        // preserving the tree, then re-resolve the actual complete question.
        if !load_older_messages(uia, guard, cid, draft)? {
            return Ok(false);
        }
    }
    anyhow::bail!("native source history exceeds navigation budget")
}
fn source_question_element(
    uia: &Uia,
    cid: &str,
    question: &str,
) -> Result<Option<IUIAutomationElement>> {
    let doc = uia.document(cid)?;
    let mut elements = vec![];
    let mut texts = vec![];
    for element in native_snapshot_elements(uia, &doc)? {
        if unsafe { element.CachedControlType()? } != UIA_TextControlTypeId {
            continue;
        }
        let text = exact_text(&unsafe { element.CachedName()? }.to_string());
        let heading = unsafe { element.CachedAriaRole()? } == "heading";
        elements.push(element);
        texts.push((heading, text));
    }
    Ok(
        native_snapshot::unique_user_question_index(&texts, &exact_text(question))?
            .map(|index| elements.swap_remove(index)),
    )
}
fn source_visible(uia: &Uia, cid: &str, question: &str) -> Result<SourceProof> {
    let full = exact_text(question);
    ensure!(
        !full.is_empty(),
        "image-only source questions cannot yet be verified"
    );
    let expected: String = navigation::normalize(question).chars().take(80).collect();
    let short = expected.chars().count() < 6;
    let doc = uia.document(cid)?;
    let doc_rect = rect(&doc)?;
    let input = uia.inputs(cid)?;
    let input_rect = rect(&input[0].0)?;
    // The rail is hidden again after restoring the right split. The native
    // composer bounds still identify this single conversation's content lane.
    let texts = native_snapshot_elements(uia, &doc)?;
    let rails: Vec<_> = texts
        .iter()
        .filter(|e| unsafe { e.CachedName() }.is_ok_and(|name| name == "Conversation turns"))
        .filter(|e| cached_visible(e))
        .collect();
    ensure!(rails.len() <= 1, "native content viewport is ambiguous");
    let content_left = if let Some(rail) = rails.first() {
        unsafe { rail.CachedBoundingRectangle()? }.right
    } else {
        input_rect.left
    };
    let (mut in_user, mut first, mut region) = (false, false, 0u32);
    let mut visible_text = vec![];
    let mut matches: Vec<SourceProof> = vec![];
    for e in texts {
        if unsafe { e.CachedControlType()? } != UIA_TextControlTypeId {
            continue;
        }
        let raw = unsafe { e.CachedName()? }.to_string();
        let role = unsafe { e.CachedAriaRole()? }.to_string();
        // These native h5 markers are verified in the host source and real AX.
        // A same word in an assistant response, quote, sidebar or editor is not
        // user-message evidence. Track DOM order before filtering visibility.
        if role == "heading" && ["You said", "Agent said"].contains(&raw.as_str()) {
            in_user = raw == "You said";
            first = in_user;
            if in_user {
                region += 1;
            }
            continue;
        }
        if !in_user || raw.trim().is_empty() {
            continue;
        }
        let is_first = first;
        first = false;
        if unsafe { e.CachedIsOffscreen()?.as_bool() } {
            continue;
        }
        let r = unsafe { e.CachedBoundingRectangle()? };
        if r.right <= r.left
            || r.bottom <= r.top
            || r.top < doc_rect.top + 60
            || r.bottom > doc_rect.bottom - 35
            || r.left < content_left
            || r.bottom > input_rect.top
        {
            continue;
        }
        let exact = is_first && exact_text(&raw) == full;
        let aligned = exact && near_native_start(uia, &e, r);
        if short {
            // Full exact plain user bubble, never substring matching short words.
            if exact {
                matches.push(SourceProof {
                    rect: r,
                    exact_user_bubble: true,
                    at_native_start: aligned,
                });
            }
        } else {
            let normalized = navigation::normalize(&raw);
            if !normalized.is_empty() {
                visible_text.push((r, normalized, region, exact, aligned));
            }
        }
    }
    if !short {
        // Keep the native user section identity while joining formatting leaves.
        // Only the actual first matching leaf anchors a match, not prior text.
        for (i, (r, text, section, exact, aligned)) in visible_text.iter().enumerate() {
            let mut joined = text.clone();
            let mut end = *r;
            for (next, fragment, next_section, _, _) in visible_text.iter().skip(i + 1).take(60) {
                if joined.contains(&expected) {
                    break;
                }
                if next_section != section || next.top - r.top > 260 {
                    break;
                }
                joined.push_str(fragment);
                end = *next;
            }
            if joined
                .find(&expected)
                .is_some_and(|offset| offset < text.len())
            {
                matches.push(SourceProof {
                    rect: RECT {
                        left: r.left.min(end.left),
                        top: r.top,
                        right: r.right.max(end.right),
                        bottom: r.bottom.max(end.bottom),
                    },
                    exact_user_bubble: *exact,
                    at_native_start: *aligned,
                });
            }
        }
    }
    matches.dedup_by(|a, b| {
        a.rect.left == b.rect.left
            && a.rect.top == b.rect.top
            && a.rect.right == b.rect.right
            && a.rect.bottom == b.rect.bottom
    });
    if matches.len() > 1 {
        // Repeated short prompts can coexist on screen. The selected native
        // turn must be the unique complete user bubble at the native start.
        let aligned: Vec<_> = matches
            .iter()
            .filter(|p| p.exact_user_bubble && p.at_native_start)
            .cloned()
            .collect();
        if aligned.len() == 1 {
            return Ok(aligned[0].clone());
        }
    }
    ensure!(
        !matches.is_empty(),
        "waiting for actual source user question in the native viewport"
    );
    ensure!(
        matches.len() == 1,
        "source user question is ambiguous in the current viewport"
    );
    Ok(matches.remove(0))
}

fn settled_source(
    uia: &Uia,
    guard: &mut Guard,
    cid: &str,
    question: &str,
    seconds: u64,
    mut check: impl FnMut(&SourceProof) -> Result<()>,
) -> Result<SourceProof> {
    let mut anchor: Option<RECT> = None;
    let mut samples = 0;
    let mut since = Instant::now();
    let started = Instant::now();
    let (mut attempts, mut valid, mut errors, mut movements) = (0u32, 0u32, 0u32, 0u32);
    let (mut total_ms, mut max_ms) = (0u128, 0u128);
    let result = wait(uia, guard, seconds, || {
        attempts += 1;
        let read_started = Instant::now();
        let observed = uia.observe(cid, || {
            let proof = source_visible(uia, cid, question)?;
            check(&proof)?;
            Ok(proof)
        });
        let elapsed = read_started.elapsed().as_millis();
        total_ms += elapsed;
        max_ms = max_ms.max(elapsed);
        let proof = match observed {
            Ok(proof) => proof,
            Err(error) => {
                errors += 1;
                anchor = None;
                samples = 0;
                return Err(error);
            }
        };
        valid += 1;
        let r = proof.rect;
        let same = anchor.is_some_and(|a| {
            [
                (a.left as i64 - r.left as i64).abs(),
                (a.top as i64 - r.top as i64).abs(),
                (a.right as i64 - r.right as i64).abs(),
                (a.bottom as i64 - r.bottom as i64).abs(),
            ]
            .iter()
            .all(|distance| *distance <= 4)
        });
        if same {
            samples += 1;
        } else {
            if anchor.is_some() {
                movements += 1;
            }
            anchor = Some(r);
            samples = 1;
            since = Instant::now();
        }
        // Keep one anchor across the entire window: cumulative slow drift
        // restarts settling rather than passing pairwise comparisons.
        ensure!(
            samples >= 3 && since.elapsed() >= Duration::from_millis(240),
            "waiting for source scrolling and layout to settle"
        );
        Ok(proof)
    });
    guard
        .source_observations
        .push(json!({"budgetMs":seconds*1000,"attempts":attempts,
        "validSamples":valid,"stableSamples":samples,"readOrProofErrors":errors,
        "positionResets":movements,"elapsedMs":started.elapsed().as_millis(),
        "totalSampleMs":total_ms,"maxSampleMs":max_ms,"complete":result.is_ok()}));
    result
}

#[derive(Default)]
struct Layout {
    hidden: bool,
    restored_maximize: bool,
}
fn pane_open(uia: &Uia, cid: &str) -> Result<bool> {
    uia.with_document(cid, || {
        Ok(uia.optional_button(cid, "Maximize Pane")?.is_some()
            || uia.optional_button(cid, "Restore Pane")?.is_some())
    })
}
fn settle(
    uia: &Uia,
    guard: &mut Guard,
    restoring: bool,
    mut post: impl FnMut() -> Result<bool>,
) -> Result<bool> {
    let start = Instant::now();
    let mut last_error = None;
    // The native pane animates its reserved width for 500ms. Reading the
    // detached/reopening webview during that transition can strand its UIA
    // provider. Keep cancellation live, then acquire fresh layout evidence.
    while start.elapsed() < Duration::from_millis(650) {
        if restoring {
            guard.restore_ready(uia)?;
            guard.input.check_epoch(guard.restore_epoch)?;
        } else {
            guard.check(uia)?;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    while start.elapsed() < Duration::from_millis(4500) {
        // Let Chromium finish the queued pane reflow before asking its new
        // accessibility provider for state. No input is sent during this wait.
        std::thread::sleep(Duration::from_millis(80));
        if restoring {
            guard.restore_ready(uia)?;
            guard.input.check_epoch(guard.restore_epoch)?;
        } else {
            guard.check(uia)?;
        }
        match post() {
            Ok(true) => return Ok(true),
            Ok(false) => last_error = None,
            Err(error) => last_error = Some(error),
        }
    }
    match last_error {
        Some(error) => Err(error),
        None => Ok(false),
    }
}
impl Layout {
    fn prepare(&mut self, uia: &Uia, cid: &str, guard: &mut Guard) -> Result<()> {
        ensure!(
            pane_open(uia, cid)?,
            "requesting right Side Panel is unavailable"
        );
        if uia.optional_button(cid, "Restore Pane")?.is_some() {
            uia.invoke(cid, "Restore Pane", guard, false)?;
            self.restored_maximize = true;
            if !settle(uia, guard, false, || {
                Ok(uia.optional_button(cid, "Maximize Pane")?.is_some())
            })? {
                // A supported pattern can return S_OK without doing anything.
                // Retry only while the original opposite state is still real.
                uia.button(cid, "Restore Pane")?;
                uia.click(cid, "Restore Pane", guard, false)?;
                ensure!(
                    settle(uia, guard, false, || Ok(uia
                        .optional_button(cid, "Maximize Pane")?
                        .is_some()))?,
                    "right Side Panel did not leave maximized mode"
                );
            }
        }
        Ok(())
    }
    fn hide(&mut self, uia: &Uia, cid: &str, guard: &mut Guard) -> Result<()> {
        self.prepare(uia, cid, guard)?;
        uia.invoke(cid, "Toggle Side Panel", guard, false)?;
        self.hidden = true;
        if !settle(uia, guard, false, || Ok(!pane_open(uia, cid)?))? {
            ensure!(
                pane_open(uia, cid)?,
                "right Side Panel state changed unexpectedly"
            );
            uia.click(cid, "Toggle Side Panel", guard, false)?;
            ensure!(
                settle(uia, guard, false, || Ok(!pane_open(uia, cid)?))?,
                "right Side Panel did not close"
            );
        }
        Ok(())
    }
    fn restore(&mut self, uia: &Uia, cid: &str, guard: &mut Guard, success: bool) -> Result<()> {
        if self.hidden || self.restored_maximize {
            guard.restore_ready(uia)?;
        }
        guard.restore_epoch = guard.input.restoration_epoch()?;
        uia.identity.check(false)?;
        if self.hidden {
            // If the user has already reopened the right pane, do not close it
            // again while cancelling. This never addresses Toggle Sidebar.
            if !pane_open(uia, cid)? {
                uia.invoke(cid, "Toggle Side Panel", guard, true)?;
                if !settle(uia, guard, true, || pane_open(uia, cid))? {
                    uia.click(cid, "Toggle Side Panel", guard, true)?;
                    ensure!(
                        settle(uia, guard, true, || pane_open(uia, cid))?,
                        "right Side Panel did not reopen"
                    );
                }
            }
            self.hidden = false;
        }
        // On success the original message must remain visible beside the tree.
        // Only failure/cancellation restores an originally maximized tree.
        if self.restored_maximize && !success {
            if uia.optional_button(cid, "Restore Pane")?.is_some() {
                self.restored_maximize = false;
                return Ok(());
            }
            let started = Instant::now();
            while uia.optional_button(cid, "Maximize Pane")?.is_none()
                && started.elapsed() < Duration::from_secs(3)
            {
                std::thread::sleep(Duration::from_millis(80));
            }
            uia.invoke(cid, "Maximize Pane", guard, true)?;
            if !settle(uia, guard, true, || {
                Ok(uia.optional_button(cid, "Restore Pane")?.is_some())
            })? {
                uia.button(cid, "Maximize Pane")?;
                uia.click(cid, "Maximize Pane", guard, true)?;
                ensure!(
                    settle(uia, guard, true, || Ok(uia
                        .optional_button(cid, "Restore Pane")?
                        .is_some()))?,
                    "right Side Panel did not restore maximized mode"
                );
            }
            self.restored_maximize = false;
        }
        if success {
            // A visible pane button can precede Chromium exposing its rebuilt
            // composer provider. Finish that live read as part of restoration,
            // before starting the three-second final stability proof.
            uia.inputs(cid)
                .context("wait for restored native composer")?;
        }
        Ok(())
    }
}

pub fn probe(hwnd: usize) -> Result<()> {
    let _apartment = Apartment::new()?;
    let uia = Uia::new(HWND(hwnd as *mut _))?;
    let mut buttons = vec![];
    for e in uia.typed(&uia.root()?, UIA_ButtonControlTypeId)? {
        let n = name(&e);
        if !(n.starts_with("Turn ") || n.contains("Pane") || n.contains("Sidebar")) {
            continue;
        }
        buttons.push(json!({"name":n,"visible":visible(&e),"rect":box_json(rect(&e)?),
            "ariaProperties":unsafe {e.CurrentAriaProperties()}.map(|s|s.to_string()).unwrap_or_default(),
            "invoke":unsafe {e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)}.is_ok(),
            "legacy":unsafe {e.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId)}.is_ok(),
            "toggle":unsafe {e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)}.is_ok(),
            "expandCollapse":unsafe {e.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)}.is_ok()}));
    }
    let docs: Vec<_> = uia
        .typed(&uia.root()?, UIA_DocumentControlTypeId)?
        .iter()
        .filter_map(|e| cid_from_url(&value(e)))
        .collect();
    emit(
        json!({"readOnly":true,"hwnd":hwnd,"pid":uia.identity.pid,"processCreated":uia.identity.created,
            "foregroundHwnd":unsafe {GetForegroundWindow()}.0 as usize,
            "isForeground":unsafe {GetForegroundWindow()}==uia.identity.hwnd,
            "conversationIds":docs,"buttons":buttons}),
    )
}
pub fn run(session: &Path, node_id: &str, owner: &str, request: &str) -> Result<()> {
    // Private diagnostic barrier, never enabled by the UI or by default.
    // The authenticated service arms one scoped request for at most ten seconds.
    let diagnostic_pause_ms = std::env::var("BRANCHLEARN_NATIVE_DIAGNOSTIC_PAUSE_MS")
        .ok()
        .map(|value| value.parse::<u64>())
        .transpose()?
        .unwrap_or(0);
    ensure!(
        diagnostic_pause_ms <= 10000,
        "invalid native diagnostic pause"
    );
    ensure!(
        request.len() == 32 && request.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid navigation request"
    );
    let _apartment = Apartment::new()?;
    let (config, _) = branchlearn::config::load_config(&std::env::current_dir()?)?;
    let target = navigation::target(session, node_id, &config.answer_capture_mode)?;
    ensure!(
        !target.question.trim().is_empty(),
        "image-only source questions cannot yet be verified"
    );
    let mut guard = Guard::new(request)?;
    let uia = Uia::new(unsafe { GetForegroundWindow() })?;
    let _lease = WindowLease::acquire(&uia.identity)?;
    uia.identity.check(true)?;
    wait(&uia, &mut guard, 3, || uia.document(owner))?;
    let marker = format!("BranchLearn navigation {request}");
    wait(&uia, &mut guard, 3, || {
        let markers = uia.named(&uia.root()?, &marker)?;
        ensure!(
            markers.len() == 1 && unsafe { markers[0].CurrentAutomationId()? } == "canvas",
            "requesting tree is not in the foreground AGY window"
        );
        Ok(())
    })?;
    // Bind HWND/PID/creation before the browser requests any legal CID switch.
    emit(
        json!({"state":"bound","requestId":request,"conversationId":target.source_conversation_id,
        "hwnd":uia.identity.hwnd.0 as usize,"pid":uia.identity.pid,"processCreated":uia.identity.created.to_string(),
        "ownerConversationId":owner,"inputPolicy":native_input::POLICY}),
    )?;
    let cid = &target.source_conversation_id;
    let mut layout = Layout::default();
    let mut phase = "source-conversation";
    let mut draft_before = None;
    let mut native_turn_action = None;
    let mut source_scroll = false;
    let mut live_observer = None;
    let mut result = (|| -> Result<Value> {
        emit(json!({"state":"progress","requestId":request,"phase":phase}))?;
        wait(&uia, &mut guard, 7, || uia.document(cid))?;
        // Keep the same event subscription through layout restoration; arm it
        // only immediately before the native turn action, never from old events.
        live_observer = Some(LiveObserver::new(&uia, cid, "")?);
        let before = uia.inputs(cid)?;
        let draft = before[0].1.clone();
        draft_before = Some(draft.clone());
        phase = "expose-timeline";
        emit(json!({"state":"progress","requestId":request,"phase":phase}))?;
        layout.prepare(&uia, cid, &mut guard)?;
        if diagnostic_pause_ms > 0 {
            phase = "diagnostic-pause";
            let until = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis()
                + u128::from(diagnostic_pause_ms);
            emit(json!({"state":"progress","requestId":request,"phase":phase,
                "durationMs":diagnostic_pause_ms,"untilEpochMs":until}))?;
            let pause_started = Instant::now();
            while pause_started.elapsed() < Duration::from_millis(diagnostic_pause_ms) {
                guard.check(&uia)?;
                uia.document(cid)?;
                ensure!(
                    uia.inputs(cid)?[0].1 == draft,
                    "composer changed during diagnostic pause"
                );
                guard.pause(&uia)?;
            }
            // Normal source/ordinal/position verification resumes unchanged.
        }
        if target.question_unique
            && navigation::normalize(&target.question).chars().count() >= 6
            && scroll_to_unique_question(&uia, &mut guard, cid, &target.question, &draft)?
        {
            source_scroll = true;
            phase = "verify-position";
            emit(json!({"state":"progress","requestId":request,"phase":phase}))?;
            settled_source(&uia, &mut guard, cid, &target.question, 5, |proof| {
                ensure!(
                    proof.exact_user_bubble,
                    "complete native user question is not visible"
                );
                ensure!(
                    uia.inputs(cid)?[0].1 == draft,
                    "composer changed during navigation"
                );
                Ok(())
            })?;
            return Ok(
                json!({"ok":true,"receipt":"native-uia-source-visible","requestId":request,
                "conversationId":cid,"userStep":target.user_step,"method":"native-source-scroll-item",
                "positionProof":"unique-complete-native-user-question"}),
            );
        }
        // Native Invoke does not need the pointer-only rail to be exposed.
        // Preserve the live split/provider whenever the semantic turn remains
        // available; expose it only on hosts that actually hide it from UIA.
        if turn_mapping(&uia, cid, &target).is_err() {
            layout.hide(&uia, cid, &mut guard)?;
        }
        let (mapping, label) = wait(&uia, &mut guard, 4, || turn_mapping(&uia, cid, &target))?;
        phase = "native-turn";
        emit(json!({"state":"progress","requestId":request,"phase":phase}))?;
        let live = live_observer.as_ref().unwrap();
        live.arm(&label)?;
        // A leading attachment can put question text below the section start.
        // Require the ENTIRE exact user question, full-transcript uniqueness,
        // and the exact target's live state. Repeated/short asks retain start.
        let unique_full_question =
            target.question_unique && navigation::normalize(&target.question).chars().count() >= 6;
        let already_positioned = source_visible(&uia, cid, &target.question)
            .is_ok_and(|p| p.exact_user_bubble && p.at_native_start);
        let mut method = uia.invoke(cid, &label, &mut guard, false)?;
        native_turn_action = Some(json!({"ordinal":mapping.ordinal,"total":mapping.total,
            "initialMethod":method,"centerFallback":false}));
        phase = "verify-position";
        emit(json!({"state":"progress","requestId":request,"phase":phase}))?;
        let mut verify = || {
            let proof = source_visible(&uia, cid, &target.question)?;
            ensure!(
                live.saw(&label) || proof.exact_user_bubble && (proof.at_native_start || unique_full_question) && target_current(&uia,cid,&label)?,
                "waiting for native announcement or selected target with exact user-bubble position"
            );
            Ok(proof)
        };
        let verify_started = Instant::now();
        let direct_click = method == "verified-element-center";
        let first_window = Duration::from_secs(if direct_click { 7 } else { 2 });
        if let Err(initial_error) = wait_for(&uia, &mut guard, first_window, &mut verify) {
            guard.check(&uia)?;
            let remaining = Duration::from_secs(7).saturating_sub(verify_started.elapsed());
            if direct_click || remaining.is_zero() {
                return Err(initial_error);
            }
            // Chromium can expose a successful UIA pattern without moving the
            // native pager. As with pane controls, retry ONCE via a freshly
            // hit-tested semantic element, never fixed coordinates. Re-resolve
            // the same source mapping and retain the original seven-second
            // verification budget and every source/draft/cancellation check.
            if !layout.hidden {
                layout.hide(&uia, cid, &mut guard)?;
            }
            let (fresh_mapping, fresh_label) = turn_mapping(&uia, cid, &target)?;
            ensure!(
                fresh_mapping.ordinal == mapping.ordinal
                    && fresh_mapping.total == mapping.total
                    && fresh_label == label,
                "native source mapping changed before retry"
            );
            ensure!(
                uia.inputs(cid)?[0].1 == draft,
                "composer changed before native turn retry"
            );
            if verify_started.elapsed() >= Duration::from_secs(7) {
                return Err(initial_error);
            }
            native_turn_action.as_mut().unwrap()["initialProofError"] =
                json!(initial_error.to_string());
            let clicked = uia.click(cid, &label, &mut guard, false)?;
            native_turn_action.as_mut().unwrap()["centerFallback"] = json!(true);
            method = format!("{method}+{clicked}");
            let remaining = Duration::from_secs(7).saturating_sub(verify_started.elapsed());
            wait_for(&uia, &mut guard, remaining, &mut verify)?;
        }
        // A first valid observation can arrive during smooth scroll/reflow.
        // Await consecutive actual samples with the original four-pixel bound.
        let stable = settled_source(&uia, &mut guard, cid, &target.question, 5, |proof| {
            let selected = target_current(&uia, cid, &label)?;
            ensure!(selected, "native target changed while scrolling");
            ensure!(
                live.saw(&label)
                    || proof.exact_user_bubble && (proof.at_native_start || unique_full_question),
                "source position proof changed while scrolling"
            );
            ensure!(
                uia.inputs(cid)?[0].1 == draft,
                "composer changed during navigation"
            );
            Ok(())
        })?;
        let selected = target_current(&uia, cid, &label)?;
        Ok(
            json!({"ok":true,"receipt":"native-uia-source-visible","requestId":request,"conversationId":cid,
            "userStep":target.user_step,"ordinal":mapping.ordinal,"total":mapping.total,"method":method,
            "targetCurrent":selected,"positionProof":if live.saw(&label){"fresh-native-announcement-and-source"}
                else if stable.at_native_start && already_positioned {"already-positioned-exact-user-bubble"}
                else if stable.at_native_start {"exact-user-bubble-at-native-start"}
                else {"unique-full-user-question-and-current-turn"}}),
        )
    })();
    // A dead sidecar/stdout must not skip cleanup of an owned right-pane change.
    let _ = emit(json!({"state":"progress","requestId":request,"phase":"restore-layout"}));
    let mut restore = layout.restore(&uia, cid, &mut guard, result.is_ok());
    if result.is_ok() && guard.cancelled {
        result = Err(anyhow::anyhow!(
            "navigation cancelled: foreground window changed"
        ));
        if restore.is_ok() {
            restore = layout.restore(&uia, cid, &mut guard, false);
        }
    }
    if result.is_ok() && restore.is_ok() {
        phase = "verify-final-position";
        let _ = emit(json!({"state":"progress","requestId":request,"phase":phase}));
        // Verify again after the actual split reflow, never certify a source
        // that the restored tree covers. This also covers maximized starts.
        let final_proof = settled_source(&uia, &mut guard, cid, &target.question, 3, |proof| {
            ensure!(
                !source_scroll || proof.exact_user_bubble,
                "complete native question changed after scrolling"
            );
            // Positive split-state proof: a stale/unavailable Restore Pane
            // lookup must never be mistaken for evidence that it is absent.
            uia.optional_button(cid, "Maximize Pane")?
                .context("verify restored split layout")?;
            ensure!(
                uia.inputs(cid)?[0].1 == *draft_before.as_ref().unwrap(),
                "composer changed after restoring tree"
            );
            Ok(())
        });
        if let Err(error) = final_proof {
            result = Err(error);
            restore = layout.restore(&uia, cid, &mut guard, false);
        }
    }
    let failed_phase = if result.is_ok() && restore.is_err() {
        "restore-layout"
    } else {
        phase
    };
    let mut output = match (result, restore) {
        (Ok(mut receipt), Ok(())) => {
            receipt["state"] = json!("complete");
            receipt["layoutRestored"] = json!(true);
            receipt["layout"] = json!("split");
            receipt
        }
        (result, restore) => {
            json!({"state":"failed","ok":false,"requestId":request,"failedPhase":failed_phase,
            "error":result.err().map(|e|format!("{e:#}")).unwrap_or_else(||"layout restoration failed".into()),
            "layoutRestored":restore.is_ok(),"restoreError":restore.err().map(|e|format!("{e:#}"))})
        }
    };
    output["inputObservation"] = guard.input.snapshot();
    output["inputObservation"]["sourceProofSamples"] = json!(guard.source_observations);
    output["inputObservation"]["nativeTurnAction"] = json!(native_turn_action);
    emit(output)
}
