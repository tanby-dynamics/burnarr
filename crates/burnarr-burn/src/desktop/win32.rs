//! Applies [`Effects`] to a real window: the shutdown block, the thread's
//! execution state, the taskbar button (`ITaskbarList3`) and its flash; and
//! hooks the window's messages for the session ending.
//!
//! GPUI answers `WM_QUERYENDSESSION` itself (always yes) and quits on
//! `WM_ENDSESSION`, in its hidden platform window. So the hook is a comctl32
//! window subclass on the main window *and* on that hidden window: each
//! answers no while the drive has the disc, and ends the burn on
//! `WM_ENDSESSION` before GPUI's own handler runs (GPUI's quit drops the
//! Burn dialog, whose burn would otherwise wait for the drive).

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_SYSTEM_REQUIRED, EXECUTION_STATE, SetThreadExecutionState,
};
use windows::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, TBPF_ERROR,
    TBPF_INDETERMINATE, TBPF_NOPROGRESS, TBPF_NORMAL, TBPFLAG, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumThreadWindows, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, GetClassNameW, WM_ENDSESSION,
    WM_NCDESTROY, WM_QUERYENDSESSION,
};
use windows::core::{BOOL, HSTRING};

use super::{Effects, Shared, State, Taskbar};

/// GPUI's hidden window, which gets the session messages too.
const GPUI_PLATFORM_WINDOW: &str = "Zed::PlatformWindow";

/// This module's subclass id.
const SUBCLASS: usize = 0x6275_726e; // "burn"

/// Progress steps on the taskbar button.
const STEPS: u64 = 1_000;

pub(super) struct Shell {
    hwnd: HWND,
    /// Made on first use, once the button exists.
    taskbar: RefCell<Option<ITaskbarList3>>,
}

impl Shell {
    /// Hooks `hwnd` and GPUI's hidden window. Each hook holds a reference to
    /// `state` until its window is destroyed.
    pub(super) fn attach(hwnd: isize, state: &Shared) -> Self {
        let hwnd = HWND(hwnd as *mut _);
        subclass(hwnd, state);
        let mut found = Vec::<HWND>::new();
        unsafe {
            EnumThreadWindows(
                GetCurrentThreadId(),
                Some(collect),
                LPARAM(&raw mut found as isize),
            )
            .ok()
            .ok();
        }
        for window in found {
            if window != hwnd && class_name(window) == GPUI_PLATFORM_WINDOW {
                subclass(window, state);
            }
        }
        Self {
            hwnd,
            taskbar: RefCell::new(None),
        }
    }

    pub(super) fn apply(&self, before: Effects, now: Effects, flash: bool) {
        unsafe {
            if now.blocks_shutdown != before.blocks_shutdown {
                if now.blocks_shutdown {
                    ShutdownBlockReasonCreate(self.hwnd, &HSTRING::from(super::SHUTDOWN_REASON))
                        .ok();
                } else {
                    ShutdownBlockReasonDestroy(self.hwnd).ok();
                }
            }
            if now.keeps_awake != before.keeps_awake {
                // The display may still turn off.
                let flags: EXECUTION_STATE = if now.keeps_awake {
                    ES_CONTINUOUS | ES_SYSTEM_REQUIRED
                } else {
                    ES_CONTINUOUS
                };
                SetThreadExecutionState(flags);
            }
            if now.taskbar != before.taskbar {
                self.taskbar(now.taskbar);
            }
            if flash {
                let info = FLASHWINFO {
                    cbSize: size_of::<FLASHWINFO>() as u32,
                    hwnd: self.hwnd,
                    dwFlags: FLASHW_TRAY,
                    uCount: 1,
                    dwTimeout: 0,
                };
                let _ = FlashWindowEx(&info);
            }
        }
    }

    unsafe fn taskbar(&self, taskbar: Taskbar) {
        let mut list = self.taskbar.borrow_mut();
        if list.is_none() {
            *list = unsafe {
                CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
                    .ok()
                    .filter(|list| list.HrInit().is_ok())
            };
        }
        let Some(list) = list.as_ref() else {
            return;
        };
        let (flag, value): (TBPFLAG, Option<u64>) = match taskbar {
            Taskbar::Clear => (TBPF_NOPROGRESS, None),
            Taskbar::Indeterminate => (TBPF_INDETERMINATE, None),
            Taskbar::Progress(fraction) => (
                TBPF_NORMAL,
                Some((fraction.clamp(0., 1.) * STEPS as f64) as u64),
            ),
            Taskbar::Error => (TBPF_ERROR, Some(STEPS)),
        };
        unsafe {
            // A value moves the button out of indeterminate, so the state
            // goes last.
            if let Some(value) = value {
                list.SetProgressValue(self.hwnd, value, STEPS).ok();
            }
            list.SetProgressState(self.hwnd, flag).ok();
        }
    }
}

impl Drop for Shell {
    /// Leaves nothing held: no shutdown block, no keep-awake, no progress.
    fn drop(&mut self) {
        let held = Effects {
            blocks_shutdown: true,
            keeps_awake: true,
            taskbar: Taskbar::Indeterminate,
        };
        self.apply(held, super::Activity::Idle.effects(), false);
    }
}

fn subclass(hwnd: HWND, state: &Shared) {
    let data = Arc::into_raw(state.clone()) as usize;
    let installed = unsafe { SetWindowSubclass(hwnd, Some(hook), SUBCLASS, data) };
    if !installed.as_bool() {
        drop(unsafe { Arc::from_raw(data as *const Mutex<State>) });
    }
}

unsafe extern "system" fn collect(hwnd: HWND, found: LPARAM) -> BOOL {
    unsafe { (*(found.0 as *mut Vec<HWND>)).push(hwnd) };
    BOOL::from(true)
}

fn class_name(hwnd: HWND) -> String {
    let mut name = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut name) };
    String::from_utf16_lossy(&name[..len.max(0) as usize])
}

/// The subclass: runs before the window's own procedure (GPUI's).
unsafe extern "system" fn hook(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    let state = data as *const Mutex<State>;
    match msg {
        WM_QUERYENDSESSION => {
            // Never blocks: only the UI thread takes the lock, and not
            // across a call that could pump messages.
            let blocks = unsafe { &*state }
                .lock()
                .map(|s| s.blocks_shutdown())
                .unwrap_or(false);
            if blocks {
                return LRESULT(0);
            }
        }
        WM_ENDSESSION => {
            if let Ok(mut state) = unsafe { &*state }.lock() {
                state.end_session(wparam.0 != 0);
            }
        }
        WM_NCDESTROY => unsafe {
            RemoveWindowSubclass(hwnd, Some(hook), SUBCLASS).ok().ok();
            drop(Arc::from_raw(state));
        },
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
