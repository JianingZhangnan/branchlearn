//! Windows UIA companion. This executable is separate from the Hook executable:
//! UIAutomation/COM are never loaded on the Stop path. No host/SDK mutation,
//! injected JS, keyboard shortcuts, composer writes, or left Sidebar actions.
use anyhow::{ensure, Result};
use branchlearn::navigation::{self, SourceTarget, TimelineMapping};
use serde_json::{json, Value};
use std::{
    io::{BufRead, Write},
    path::Path,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};
use windows::{
    core::{BSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, FILETIME, HANDLE, HWND, POINT, RECT},
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
                COINIT_MULTITHREADED,
            },
            Threading::{
                GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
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
fn last_input() -> Result<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        ..Default::default()
    };
    ensure!(
        unsafe { GetLastInputInfo(&mut info).as_bool() },
        "input observation unavailable"
    );
    Ok(info.dwTime)
}
struct Uia {
    api: IUIAutomation,
    root: IUIAutomationElement,
    identity: Identity,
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
        let root = unsafe { api.ElementFromHandle(hwnd)? };
        Ok(Self {
            api,
            root,
            identity,
        })
    }
    fn find(
        &self,
        parent: &IUIAutomationElement,
        property: UIA_PROPERTY_ID,
        wanted: impl Into<windows::Win32::System::Variant::VARIANT>,
    ) -> Result<Vec<IUIAutomationElement>> {
        let wanted = wanted.into();
        let condition = unsafe { self.api.CreatePropertyCondition(property, &wanted)? };
        let array = unsafe { parent.FindAll(TreeScope_Descendants, &condition)? };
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
        let docs: Vec<_> = self
            .typed(&self.root, UIA_DocumentControlTypeId)?
            .into_iter()
            .filter(|e| cid_from_url(&value(e)).as_deref() == Some(cid))
            .collect();
        ensure!(
            docs.len() == 1,
            "waiting for the unique source conversation"
        );
        Ok(docs[0].clone())
    }
    fn is_native(&self, element: &IUIAutomationElement, cid: &str) -> bool {
        let walker = match unsafe { self.api.ControlViewWalker() } {
            Ok(v) => v,
            Err(_) => return false,
        };
        let mut current = element.clone();
        for _ in 0..90 {
            if unsafe { current.CurrentControlType() }.ok() == Some(UIA_DocumentControlTypeId) {
                let url = value(&current);
                if url.starts_with("plugin:") {
                    return false;
                }
                if cid_from_url(&url).as_deref() == Some(cid) {
                    return true;
                }
            }
            current = match unsafe { walker.GetParentElement(&current) } {
                Ok(p) => p,
                Err(_) => return false,
            };
        }
        false
    }
    fn button(&self, cid: &str, label: &str) -> Result<IUIAutomationElement> {
        let doc = self.document(cid)?;
        let found: Vec<_> = self
            .named(&doc, label)?
            .into_iter()
            .filter(|e| {
                visible(e)
                    && unsafe { e.CurrentControlType() }.ok() == Some(UIA_ButtonControlTypeId)
                    && self.is_native(e, cid)
            })
            .collect();
        ensure!(
            found.len() == 1,
            "native {label} button is unavailable or ambiguous"
        );
        Ok(found[0].clone())
    }
    fn inputs(&self, cid: &str) -> Result<Vec<(IUIAutomationElement, String)>> {
        let doc = self.document(cid)?;
        let all = self.named(&doc, "Message input")?;
        let inputs: Vec<_> = all
            .into_iter()
            .filter(|e| self.is_native(e, cid))
            .filter(|e| {
                unsafe { e.CurrentControlType() }
                    .is_ok_and(|t| t == UIA_ComboBoxControlTypeId || t == UIA_EditControlTypeId)
            })
            .map(|e| {
                let v = value(&e);
                (e, v)
            })
            .collect();
        ensure!(
            inputs.len() == 1,
            "multiple or unavailable native conversation inputs"
        );
        Ok(inputs)
    }
    fn invoke(&self, cid: &str, label: &str, guard: &mut Guard, restoring: bool) -> Result<String> {
        self.activate(cid, label, guard, restoring, false)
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
        if !restoring {
            guard.check(self)?;
        }
        let e = self.button(cid, label)?;
        // UIA actions work without taking composer focus or sending any key.
        if !force_click {
            if let Ok(pattern) =
                unsafe { e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) }
            {
                unsafe {
                    pattern.Invoke()?;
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
        ensure!(
            !restoring || last_input()? == guard.input,
            "layout restoration deferred after user input"
        );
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
            SetCursorPos(point.x, point.y)?;
        }
        let inputs = [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP].map(|flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    dwExtraInfo: 0x424c4e4156,
                    ..Default::default()
                },
            },
        });
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        guard.input = last_input()?;
        let mut after = POINT::default();
        unsafe {
            GetCursorPos(&mut after)?;
        }
        if after.x == point.x && after.y == point.y {
            unsafe {
                SetCursorPos(before.x, before.y)?;
            }
        }
        ensure!(sent == 2, "native semantic click was rejected");
        guard.input = last_input()?;
        Ok("verified-element-center".into())
    }
}
struct Guard {
    input: u32,
    started: Instant,
    cancel: mpsc::Receiver<()>,
    cancelled: bool,
}
impl Guard {
    fn new() -> Self {
        let (tx, cancel) = mpsc::channel();
        std::thread::spawn(move || {
            // EOF (sidecar crash/exit) also cancels and lets the helper restore.
            let mut line = String::new();
            let _ = std::io::stdin().lock().read_line(&mut line);
            let _ = tx.send(());
        });
        Self {
            input: last_input().unwrap_or(0),
            started: Instant::now(),
            cancel,
            cancelled: false,
        }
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
        ensure!(
            last_input()? == self.input,
            "navigation cancelled: user intervened"
        );
        Ok(())
    }
    fn pause(&mut self, uia: &Uia) -> Result<()> {
        self.check(uia)?;
        std::thread::sleep(Duration::from_millis(80));
        self.check(uia)
    }
}
fn wait<T>(
    uia: &Uia,
    guard: &mut Guard,
    seconds: u64,
    mut f: impl FnMut() -> Result<T>,
) -> Result<T> {
    let start = Instant::now();
    let mut last = None;
    while start.elapsed() < Duration::from_secs(seconds) {
        guard.check(uia)?;
        match f() {
            Ok(v) => return Ok(v),
            Err(e) => last = Some(e),
        }
        guard.pause(uia)?;
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("native navigation timed out")))
}

fn turn_mapping(uia: &Uia, cid: &str, target: &SourceTarget) -> Result<(TimelineMapping, String)> {
    let doc = uia.document(cid)?;
    let rails: Vec<_> = uia
        .named(&doc, "Conversation turns")?
        .into_iter()
        .filter(|e| visible(e) && uia.is_native(e, cid))
        .collect();
    ensure!(
        rails.len() == 1,
        "native timeline is hidden or multiple conversation panes are present"
    );
    let turns = uia.typed(&rails[0], UIA_ButtonControlTypeId)?;
    let mut totals = std::collections::BTreeSet::new();
    for e in turns.iter().filter(|e| visible(e)) {
        let n = name(e);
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
        .filter(|e| name(e) == label && visible(e))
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

// Native N() announces this exact string only after historical page resolution,
// scrollIntoView, and native highlight. Subscribe BEFORE invocation: an old
// announcement or a dot's aria-current can never qualify as completion.
#[windows::core::implement(IUIAutomationEventHandler)]
struct LiveHandler {
    messages: Arc<Mutex<Vec<String>>>,
    expected: String,
    api: IUIAutomation,
}
impl IUIAutomationEventHandler_Impl for LiveHandler_Impl {
    fn HandleAutomationEvent(
        &self,
        sender: windows::core::Ref<'_, IUIAutomationElement>,
        _: UIA_EVENT_ID,
    ) -> windows::core::Result<()> {
        if let Some(sender) = sender.as_ref() {
            let mut text = name(sender);
            // Chromium can emit on an unnamed aria-live container; its Text
            // child, rather than the container Name, carries the announcement.
            if text != self.expected {
                let condition = unsafe {
                    self.api.CreatePropertyCondition(
                        UIA_NamePropertyId,
                        &self.expected.as_str().into(),
                    )?
                };
                if let Ok(children) = unsafe { sender.FindAll(TreeScope_Descendants, &condition) } {
                    let count = unsafe { children.Length()? };
                    if count <= 8
                        && (0..count).any(|i| {
                            unsafe { children.GetElement(i) }.is_ok_and(|e| {
                                unsafe { e.CurrentControlType() }.ok()
                                    != Some(UIA_ButtonControlTypeId)
                            })
                        })
                    {
                        text = self.expected.clone();
                    }
                }
            }
            if text == self.expected
                && unsafe { sender.CurrentControlType()? } != UIA_ButtonControlTypeId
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
}
impl LiveObserver {
    fn new(uia: &Uia, cid: &str, label: &str) -> Result<Self> {
        let doc = uia.document(cid)?;
        let messages = Arc::new(Mutex::new(vec![]));
        let handler: IUIAutomationEventHandler = LiveHandler {
            messages: messages.clone(),
            expected: label.to_owned(),
            api: uia.api.clone(),
        }
        .into();
        unsafe {
            uia.api.AddAutomationEventHandler(
                UIA_LiveRegionChangedEventId,
                &doc,
                TreeScope_Subtree,
                None,
                &handler,
            )?;
        }
        Ok(Self {
            api: uia.api.clone(),
            doc,
            handler,
            messages,
        })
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
fn source_visible(uia: &Uia, cid: &str, question: &str) -> Result<RECT> {
    let expected: String = navigation::normalize(question).chars().take(80).collect();
    ensure!(
        expected.chars().count() >= 6,
        "source question lacks verifiable visible text"
    );
    let doc = uia.document(cid)?;
    let doc_rect = rect(&doc)?;
    let rails: Vec<_> = uia
        .named(&doc, "Conversation turns")?
        .into_iter()
        .filter(|e| visible(e) && uia.is_native(e, cid))
        .collect();
    ensure!(rails.len() == 1, "native content viewport is ambiguous");
    let content_left = rect(&rails[0])?.right;
    let input = uia.inputs(cid)?;
    let input_top = rect(&input[0].0)?.top;
    let mut matches = vec![];
    let cache = unsafe { uia.api.CreateCacheRequest()? };
    unsafe {
        cache.AddProperty(UIA_NamePropertyId)?;
        cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
        cache.AddProperty(UIA_IsOffscreenPropertyId)?;
    }
    let condition = unsafe {
        uia.api
            .CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_TextControlTypeId.0.into())?
    };
    let texts = unsafe { doc.FindAllBuildCache(TreeScope_Descendants, &condition, &cache)? };
    let count = unsafe { texts.Length()? };
    ensure!(count <= 16000, "native text exceeds observation budget");
    // Native Markdown may split formatting into adjacent Text leaves. Collect
    // only on-screen text in visual reading order, outside every input/sidecar.
    let mut visible_text = vec![];
    for i in 0..count {
        let e = unsafe { texts.GetElement(i)? };
        if unsafe { e.CachedIsOffscreen()?.as_bool() } {
            continue;
        }
        let r = unsafe { e.CachedBoundingRectangle()? };
        if r.right <= r.left
            || r.bottom <= r.top
            || r.top < doc_rect.top + 60
            || r.bottom > doc_rect.bottom - 35
            || r.left < content_left
            || r.bottom > input_top
        {
            continue;
        }
        let n = unsafe { e.CachedName()? }.to_string();
        let n = navigation::normalize(&n);
        if n.is_empty() || !uia.is_native(&e, cid) {
            continue;
        }
        let walker = unsafe { uia.api.ControlViewWalker()? };
        let mut ancestor = e.clone();
        let mut editable = false;
        for _ in 0..80 {
            let ty = unsafe { ancestor.CurrentControlType()? };
            if ty == UIA_EditControlTypeId || ty == UIA_ComboBoxControlTypeId {
                editable = true;
                break;
            }
            if ty == UIA_DocumentControlTypeId {
                break;
            }
            match unsafe { walker.GetParentElement(&ancestor) } {
                Ok(parent) => ancestor = parent,
                Err(_) => break,
            }
        }
        if editable {
            continue;
        }
        visible_text.push((r, n));
    }
    visible_text.sort_by_key(|(r, _)| (r.top, r.left));
    for (i, (r, text)) in visible_text.iter().enumerate() {
        let mut joined = text.clone();
        let mut end = *r;
        for (next, fragment) in visible_text.iter().skip(i + 1).take(60) {
            if joined.contains(&expected) {
                break;
            }
            if next.top - r.top > 260 {
                break;
            }
            joined.push_str(fragment);
            end = *next;
        }
        if joined
            .find(&expected)
            .is_some_and(|offset| offset < text.len())
        {
            // Count the actual starting Text leaf only. Earlier unrelated
            // leaves must not manufacture duplicate matches for the same span.
            matches.push(RECT {
                left: r.left.min(end.left),
                top: r.top,
                right: r.right.max(end.right),
                bottom: r.bottom.max(end.bottom),
            });
        }
    }
    ensure!(
        !matches.is_empty(),
        "waiting for actual source question in the native viewport"
    );
    // Repeated text elsewhere in the same viewport is ambiguous, not success.
    matches.dedup_by(|a, b| {
        a.left == b.left && a.top == b.top && a.right == b.right && a.bottom == b.bottom
    });
    ensure!(
        matches.len() == 1,
        "source question is ambiguous in the current viewport"
    );
    Ok(matches[0])
}

#[derive(Default)]
struct Layout {
    hidden: bool,
    restored_maximize: bool,
}
fn pane_open(uia: &Uia, cid: &str) -> Result<bool> {
    uia.document(cid)?;
    Ok(uia.button(cid, "Maximize Pane").is_ok() || uia.button(cid, "Restore Pane").is_ok())
}
fn settle(
    uia: &Uia,
    guard: &mut Guard,
    restoring: bool,
    mut post: impl FnMut() -> Result<bool>,
) -> Result<bool> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(1100) {
        if restoring {
            uia.identity.check(false)?;
        } else {
            guard.check(uia)?;
        }
        if post()? {
            return Ok(true);
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    Ok(false)
}
impl Layout {
    fn hide(&mut self, uia: &Uia, cid: &str, guard: &mut Guard) -> Result<()> {
        ensure!(
            pane_open(uia, cid)?,
            "requesting right Side Panel is unavailable"
        );
        if uia.button(cid, "Restore Pane").is_ok() {
            uia.invoke(cid, "Restore Pane", guard, false)?;
            self.restored_maximize = true;
            if !settle(uia, guard, false, || {
                Ok(uia.button(cid, "Maximize Pane").is_ok())
            })? {
                // A supported pattern can return S_OK without doing anything.
                // Retry only while the original opposite state is still real.
                uia.button(cid, "Restore Pane")?;
                uia.click(cid, "Restore Pane", guard, false)?;
                ensure!(
                    settle(uia, guard, false, || Ok(uia
                        .button(cid, "Maximize Pane")
                        .is_ok()))?,
                    "right Side Panel did not leave maximized mode"
                );
            }
        }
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
    fn restore(&mut self, uia: &Uia, cid: &str, guard: &mut Guard) -> Result<()> {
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
        if self.restored_maximize {
            if uia.button(cid, "Restore Pane").is_ok() {
                self.restored_maximize = false;
                return Ok(());
            }
            let started = Instant::now();
            while uia.button(cid, "Maximize Pane").is_err()
                && started.elapsed() < Duration::from_secs(3)
            {
                std::thread::sleep(Duration::from_millis(80));
            }
            uia.invoke(cid, "Maximize Pane", guard, true)?;
            if !settle(uia, guard, true, || {
                Ok(uia.button(cid, "Restore Pane").is_ok())
            })? {
                uia.button(cid, "Maximize Pane")?;
                uia.click(cid, "Maximize Pane", guard, true)?;
                ensure!(
                    settle(uia, guard, true, || Ok(uia
                        .button(cid, "Restore Pane")
                        .is_ok()))?,
                    "right Side Panel did not restore maximized mode"
                );
            }
            self.restored_maximize = false;
        }
        Ok(())
    }
}

pub fn probe(hwnd: usize) -> Result<()> {
    let _apartment = Apartment::new()?;
    let uia = Uia::new(HWND(hwnd as *mut _))?;
    let mut buttons = vec![];
    for e in uia.typed(&uia.root, UIA_ButtonControlTypeId)? {
        let n = name(&e);
        if !(n.starts_with("Turn ") || n.contains("Pane") || n.contains("Sidebar")) {
            continue;
        }
        buttons.push(json!({"name":n,"visible":visible(&e),"rect":box_json(rect(&e)?),
            "invoke":unsafe {e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)}.is_ok(),
            "legacy":unsafe {e.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId)}.is_ok()}));
    }
    let docs: Vec<_> = uia
        .typed(&uia.root, UIA_DocumentControlTypeId)?
        .iter()
        .filter_map(|e| cid_from_url(&value(e)))
        .collect();
    emit(
        json!({"readOnly":true,"hwnd":hwnd,"pid":uia.identity.pid,"processCreated":uia.identity.created,"conversationIds":docs,"buttons":buttons}),
    )
}
pub fn run(session: &Path, node_id: &str, owner: &str, request: &str) -> Result<()> {
    ensure!(
        request.len() == 32 && request.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid navigation request"
    );
    let _apartment = Apartment::new()?;
    let (config, _) = branchlearn::config::load_config(&std::env::current_dir()?)?;
    let target = navigation::target(session, node_id, &config.answer_capture_mode)?;
    let mut guard = Guard::new();
    let uia = Uia::new(unsafe { GetForegroundWindow() })?;
    uia.identity.check(true)?;
    uia.document(owner)?;
    let marker = format!("BranchLearn navigation {request}");
    wait(&uia, &mut guard, 3, || {
        ensure!(
            uia.named(&uia.root, &marker)?.len() == 1,
            "requesting tree is not in the foreground AGY window"
        );
        Ok(())
    })?;
    // Bind HWND/PID/creation before the browser requests any legal CID switch.
    emit(
        json!({"state":"bound","requestId":request,"conversationId":target.source_conversation_id,
        "hwnd":uia.identity.hwnd.0 as usize,"pid":uia.identity.pid,"processCreated":uia.identity.created.to_string()}),
    )?;
    let cid = &target.source_conversation_id;
    let mut layout = Layout::default();
    let mut phase = "source-conversation";
    let result = (|| -> Result<Value> {
        emit(json!({"state":"progress","requestId":request,"phase":phase}))?;
        wait(&uia, &mut guard, 7, || uia.document(cid))?;
        let before = uia.inputs(cid)?;
        let draft = before[0].1.clone();
        phase = "expose-timeline";
        emit(json!({"state":"progress","requestId":request,"phase":phase}))?;
        layout.hide(&uia, cid, &mut guard)?;
        let (mapping, label) = wait(&uia, &mut guard, 4, || turn_mapping(&uia, cid, &target))?;
        phase = "native-turn";
        emit(json!({"state":"progress","requestId":request,"phase":phase}))?;
        let live = LiveObserver::new(&uia, cid, &label)?;
        let method = uia.invoke(cid, &label, &mut guard, false)?;
        phase = "verify-position";
        emit(json!({"state":"progress","requestId":request,"phase":phase}))?;
        let positioned = wait(&uia, &mut guard, 7, || {
            ensure!(
                live.saw(&label),
                "waiting for native scroll/highlight announcement"
            );
            source_visible(&uia, cid, &target.question)
        })?;
        // Native smooth scrolling must settle, and input values must not change.
        std::thread::sleep(Duration::from_millis(180));
        guard.check(&uia)?;
        let stable = source_visible(&uia, cid, &target.question)?;
        ensure!(
            (stable.top - positioned.top).abs() <= 4,
            "native source is still moving"
        );
        ensure!(
            uia.inputs(cid)?[0].1 == draft,
            "composer changed during navigation"
        );
        Ok(
            json!({"ok":true,"receipt":"native-uia-source-visible","requestId":request,"conversationId":cid,
            "userStep":target.user_step,"ordinal":mapping.ordinal,"total":mapping.total,"method":method}),
        )
    })();
    emit(json!({"state":"progress","requestId":request,"phase":"restore-layout"}))?;
    let restore = layout.restore(&uia, cid, &mut guard);
    let output = match (result, restore) {
        (Ok(mut receipt), Ok(())) => {
            receipt["state"] = json!("complete");
            receipt["layoutRestored"] = json!(true);
            receipt
        }
        (result, restore) => {
            json!({"state":"failed","ok":false,"requestId":request,"failedPhase":phase,
            "error":result.err().map(|e|e.to_string()).unwrap_or_else(||"layout restoration failed".into()),
            "layoutRestored":restore.is_ok(),"restoreError":restore.err().map(|e|e.to_string())})
        }
    };
    emit(output)
}
