"""Short, read-only input-kind trace for an explicitly selected test window.

Never sends input. Records event categories only, without key codes, text, or
pointer coordinates. Private reports must remain outside Git.
"""
import argparse
import ctypes
from ctypes import wintypes
import json
from pathlib import Path
import time


def observe(hwnd, seconds):
    user = ctypes.WinDLL('user32', use_last_error=True)
    kernel = ctypes.WinDLL('kernel32', use_last_error=True)
    callback_type = ctypes.WINFUNCTYPE(ctypes.c_ssize_t, ctypes.c_int,
                                       wintypes.WPARAM, wintypes.LPARAM)
    user.SetWindowsHookExW.argtypes = [ctypes.c_int, callback_type, wintypes.HINSTANCE, wintypes.DWORD]
    user.SetWindowsHookExW.restype = wintypes.HANDLE
    user.CallNextHookEx.argtypes = [wintypes.HANDLE, ctypes.c_int, wintypes.WPARAM, wintypes.LPARAM]
    user.CallNextHookEx.restype = ctypes.c_ssize_t
    user.UnhookWindowsHookEx.argtypes = [wintypes.HANDLE]
    user.GetForegroundWindow.restype = wintypes.HWND
    kernel.GetModuleHandleW.argtypes = [wintypes.LPCWSTR]
    kernel.GetModuleHandleW.restype = wintypes.HMODULE
    events = []
    class MouseEvent(ctypes.Structure):
        _fields_ = [('point', wintypes.POINT), ('data', wintypes.DWORD),
                    ('flags', wintypes.DWORD), ('time', wintypes.DWORD),
                    ('extra', ctypes.c_size_t)]

    class KeyEvent(ctypes.Structure):
        _fields_ = [('key', wintypes.DWORD), ('scan', wintypes.DWORD),
                    ('flags', wintypes.DWORD), ('time', wintypes.DWORD),
                    ('extra', ctypes.c_size_t)]
    mouse_types = {0x200: 'pointer-move', 0x201: 'button-down', 0x202: 'button-up',
                   0x204: 'button-down', 0x205: 'button-up', 0x207: 'button-down',
                   0x208: 'button-up', 0x20a: 'wheel', 0x20e: 'wheel',
                   0x20b: 'button-down', 0x20c: 'button-up'}

    def record(kind, tag=0, injected=False):
        foreground = int(user.GetForegroundWindow() or 0)
        if foreground == hwnd and len(events) < 1000:
            events.append({'epochMs': time.time_ns() / 1_000_000, 'kind': kind,
                           'foregroundHwnd': foreground, 'inputTagHex': hex(tag),
                           'injected': injected})

    @callback_type
    def mouse(code, event, pointer):
        if code >= 0 and event in mouse_types:
            data = ctypes.cast(pointer, ctypes.POINTER(MouseEvent)).contents
            record(mouse_types[event], data.extra, bool(data.flags & 1))
        return user.CallNextHookEx(None, code, event, pointer)

    @callback_type
    def keyboard(code, event, pointer):
        if code >= 0:
            data = ctypes.cast(pointer, ctypes.POINTER(KeyEvent)).contents
            record('keyboard', data.extra, bool(data.flags & 0x10))
        return user.CallNextHookEx(None, code, event, pointer)

    hooks = []
    started = time.time_ns() / 1_000_000
    try:
        for identifier, callback in [(14, mouse), (13, keyboard)]:
            hook = user.SetWindowsHookExW(identifier, callback, kernel.GetModuleHandleW(None), 0)
            if not hook:
                raise ctypes.WinError(ctypes.get_last_error())
            hooks.append(hook)
        print('read-only input observer ready', flush=True)
        deadline = time.monotonic() + seconds
        message = wintypes.MSG()
        while time.monotonic() < deadline:
            while user.PeekMessageW(ctypes.byref(message), None, 0, 0, 1):
                user.TranslateMessage(ctypes.byref(message))
                user.DispatchMessageW(ctypes.byref(message))
            time.sleep(.005)
    finally:
        for hook in hooks:
            user.UnhookWindowsHookEx(hook)
    return {'readOnly': True, 'hwnd': hwnd, 'startedEpochMs': started,
            'endedEpochMs': time.time_ns() / 1_000_000, 'events': events,
            'eventLimitReached': len(events) >= 1000,
            'counts': {kind: sum(e['kind'] == kind for e in events)
                       for kind in sorted({e['kind'] for e in events})}}


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--hwnd', required=True, type=int)
    parser.add_argument('--seconds', type=float, default=12)
    parser.add_argument('--report', required=True, type=Path)
    args = parser.parse_args()
    if not 1 <= args.seconds <= 60:
        parser.error('Observation duration must be 1..60 seconds')
    if any((p / '.git').exists() for p in args.report.resolve().parents):
        parser.error('Reports must remain outside Git worktrees')
    result = observe(args.hwnd, args.seconds)
    args.report.write_text(json.dumps(result, indent=2), encoding='utf8')
    print(json.dumps({'counts': result['counts'], 'readOnly': True}))
