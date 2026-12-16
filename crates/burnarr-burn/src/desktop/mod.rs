//! What Windows should do around a burn: hold off shutdown while the drive
//! has the disc, keep the machine awake, and show the burn on the taskbar
//! button. The rules are plain data here ([`Activity::effects`]); applying
//! them to a window is the platform module's job, and [`Desktop`] joins the
//! two.

use std::sync::{Arc, Mutex};

use crate::SessionEnd;

#[cfg(windows)]
mod win32;

/// Why burnarr holds off a shutdown, shown by Windows on its "apps are
/// preventing shutdown" screen.
pub const SHUTDOWN_REASON: &str = "Burning a CD · shutting down now leaves the disc unusable";

/// What the burn is doing, as far as the desktop is concerned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Activity {
    /// No burn: setup, or no Burn dialog.
    Idle,
    Converting,
    Preparing,
    Writing {
        fraction: f64,
    },
    Finishing,
    /// Cancelled once the drive had the disc: waiting for it to let go.
    Stopping {
        fraction: f64,
    },
    Done,
    Failed,
}

/// What the desktop shows and holds for one [`Activity`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effects {
    /// Answer "no" when Windows asks to end the session, with
    /// [`SHUTDOWN_REASON`].
    pub blocks_shutdown: bool,
    /// Keep the system (not the display) awake.
    pub keeps_awake: bool,
    pub taskbar: Taskbar,
}

/// The taskbar button's progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Taskbar {
    /// No progress shown.
    Clear,
    /// Busy, with no measure of how far.
    Indeterminate,
    /// How far, 0 to 1.
    Progress(f64),
    /// The burn failed: a red bar.
    Error,
}

impl Activity {
    pub fn effects(self) -> Effects {
        use Activity::*;
        Effects {
            blocks_shutdown: matches!(
                self,
                Preparing | Writing { .. } | Finishing | Stopping { .. }
            ),
            keeps_awake: !matches!(self, Idle | Done | Failed),
            taskbar: match self {
                Idle | Done => Taskbar::Clear,
                Converting | Preparing => Taskbar::Indeterminate,
                Writing { fraction } | Stopping { fraction } => Taskbar::Progress(fraction),
                Finishing => Taskbar::Progress(1.),
                Failed => Taskbar::Error,
            },
        }
    }

    /// Done or Failed: the result screen.
    fn is_result(self) -> bool {
        matches!(self, Activity::Done | Activity::Failed)
    }
}

/// What the window's message hook and [`Desktop::show`] share.
struct State {
    activity: Activity,
    /// The running burn, ended if the session ends.
    burn: Option<SessionEnd>,
    flashes: usize,
}

impl State {
    fn blocks_shutdown(&self) -> bool {
        self.activity.effects().blocks_shutdown
    }

    fn end_session(&mut self, ending: bool) {
        if ending && let Some(burn) = self.burn.take() {
            burn.end();
        }
    }
}

type Shared = Arc<Mutex<State>>;

/// Burnarr's main window as Windows' desktop sees it during a burn. Call
/// [`Desktop::show`] on the window's thread whenever the burn moves on.
///
/// On Windows, with a window, it hooks the window's messages: while the
/// drive has the disc, `WM_QUERYENDSESSION` answers no and the window
/// registers [`SHUTDOWN_REASON`]; a `WM_ENDSESSION` that ends the session
/// anyway ends the burn ([`SessionEnd`]) without waiting. Elsewhere, or
/// detached, it only keeps the state.
pub struct Desktop {
    state: Shared,
    #[cfg(windows)]
    shell: Option<win32::Shell>,
}

impl Desktop {
    /// Tracks the burn without touching any window: for tests, and for
    /// platforms without the integration.
    pub fn detached() -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                activity: Activity::Idle,
                burn: None,
                flashes: 0,
            })),
            #[cfg(windows)]
            shell: None,
        }
    }

    /// For the top-level window `hwnd` (a Win32 `HWND`), on the thread that
    /// owns it. Detached off Windows or without a window.
    pub fn for_window(hwnd: Option<isize>) -> Self {
        #[allow(unused_mut)]
        let mut desktop = Self::detached();
        #[cfg(windows)]
        {
            desktop.shell = hwnd.map(|hwnd| win32::Shell::attach(hwnd, &desktop.state));
        }
        #[cfg(not(windows))]
        let _ = hwnd;
        desktop
    }

    /// The burn is now doing `activity`; `burn` ends it if the session
    /// ends. `active`: whether burnarr's window is in front, so a result
    /// needn't flash the taskbar.
    pub fn show(&self, activity: Activity, burn: Option<SessionEnd>, active: bool) {
        let (before, flash) = {
            let mut state = self.state.lock().unwrap();
            let before = state.activity;
            let flash = activity.is_result() && !before.is_result() && !active;
            state.activity = activity;
            state.burn = burn.filter(|_| activity.effects().keeps_awake);
            state.flashes += usize::from(flash);
            (before, flash)
        };
        #[cfg(windows)]
        if let Some(shell) = &self.shell {
            shell.apply(before.effects(), activity.effects(), flash);
        }
        #[cfg(not(windows))]
        let _ = (before, flash);
    }

    /// What the desktop holds and shows now.
    pub fn effects(&self) -> Effects {
        self.state.lock().unwrap().activity.effects()
    }

    /// How many times a result has flashed the taskbar button.
    pub fn flashes(&self) -> usize {
        self.state.lock().unwrap().flashes
    }

    /// `WM_QUERYENDSESSION`: whether Windows may end the session now.
    pub fn query_end_session(&self) -> bool {
        !self.state.lock().unwrap().blocks_shutdown()
    }

    /// `WM_ENDSESSION`: `ending` is whether the session really ends (false
    /// when the shutdown was called off).
    pub fn end_session(&self, ending: bool) {
        self.state.lock().unwrap().end_session(ending);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_drive_holding_the_disc_blocks_shutdown() {
        let blocks = |activity: Activity| activity.effects().blocks_shutdown;
        assert!(!blocks(Activity::Idle));
        assert!(!blocks(Activity::Converting));
        assert!(blocks(Activity::Preparing));
        assert!(blocks(Activity::Writing { fraction: 0.5 }));
        assert!(blocks(Activity::Finishing));
        assert!(blocks(Activity::Stopping { fraction: 0.5 }));
        assert!(!blocks(Activity::Done));
        assert!(!blocks(Activity::Failed));
    }

    #[test]
    fn the_machine_stays_awake_from_burn_until_the_result() {
        let awake = |activity: Activity| activity.effects().keeps_awake;
        assert!(!awake(Activity::Idle));
        assert!(awake(Activity::Converting));
        assert!(awake(Activity::Preparing));
        assert!(awake(Activity::Writing { fraction: 0.1 }));
        assert!(awake(Activity::Finishing));
        assert!(awake(Activity::Stopping { fraction: 0.1 }));
        assert!(!awake(Activity::Done));
        assert!(!awake(Activity::Failed));
    }

    #[test]
    fn the_taskbar_button_spins_until_writing_then_shows_progress() {
        let taskbar = |activity: Activity| activity.effects().taskbar;
        assert_eq!(taskbar(Activity::Idle), Taskbar::Clear);
        assert_eq!(taskbar(Activity::Converting), Taskbar::Indeterminate);
        assert_eq!(taskbar(Activity::Preparing), Taskbar::Indeterminate);
        assert_eq!(
            taskbar(Activity::Writing { fraction: 0.25 }),
            Taskbar::Progress(0.25)
        );
        assert_eq!(taskbar(Activity::Finishing), Taskbar::Progress(1.));
        assert_eq!(
            taskbar(Activity::Stopping { fraction: 0.4 }),
            Taskbar::Progress(0.4)
        );
        assert_eq!(taskbar(Activity::Done), Taskbar::Clear);
        assert_eq!(taskbar(Activity::Failed), Taskbar::Error);
    }

    const ACTIVE: bool = true;
    const UNFOCUSED: bool = false;

    #[test]
    fn the_result_flashes_the_taskbar_once_when_burnarr_is_in_the_background() {
        let desktop = Desktop::detached();
        desktop.show(Activity::Writing { fraction: 1. }, None, UNFOCUSED);
        assert_eq!(desktop.flashes(), 0);
        desktop.show(Activity::Done, None, UNFOCUSED);
        assert_eq!(desktop.flashes(), 1);
        desktop.show(Activity::Done, None, UNFOCUSED);
        assert_eq!(desktop.flashes(), 1, "once");

        desktop.show(Activity::Idle, None, UNFOCUSED);
        desktop.show(Activity::Failed, None, UNFOCUSED);
        assert_eq!(desktop.flashes(), 2);
    }

    #[test]
    fn the_result_doesnt_flash_when_burnarr_is_in_front() {
        let desktop = Desktop::detached();
        desktop.show(Activity::Finishing, None, ACTIVE);
        desktop.show(Activity::Done, None, ACTIVE);
        assert_eq!(desktop.flashes(), 0);
    }

    #[test]
    fn windows_may_end_the_session_unless_the_drive_has_the_disc() {
        let desktop = Desktop::detached();
        assert!(desktop.query_end_session());
        desktop.show(Activity::Converting, None, ACTIVE);
        assert!(desktop.query_end_session());
        desktop.show(Activity::Writing { fraction: 0.2 }, None, ACTIVE);
        assert!(!desktop.query_end_session());
        desktop.show(Activity::Failed, None, ACTIVE);
        assert!(desktop.query_end_session());
    }

    #[test]
    fn a_session_that_ends_anyway_ends_the_running_burn() {
        let desktop = Desktop::detached();
        let burn = SessionEnd::default();
        desktop.show(
            Activity::Writing { fraction: 0.2 },
            Some(burn.clone()),
            ACTIVE,
        );

        desktop.end_session(false);
        assert!(!burn.is_ended(), "the shutdown was called off");
        desktop.end_session(true);
        assert!(burn.is_ended());
    }

    #[test]
    fn a_session_ending_after_the_burn_touches_nothing() {
        let desktop = Desktop::detached();
        let burn = SessionEnd::default();
        desktop.show(Activity::Converting, Some(burn.clone()), ACTIVE);
        desktop.show(Activity::Done, None, ACTIVE);
        desktop.end_session(true);
        assert!(!burn.is_ended());
    }
}
