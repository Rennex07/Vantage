use std::{
    io,
    process::{Child, Command},
    time::{Duration, Instant},
};

use smithay::{
    input::{keyboard::keysyms, pointer::MotionEvent},
    utils::{Logical, Point, SERIAL_COUNTER},
};

use super::State;
use crate::{
    lock_auth::{Password, SERVICE_PATH},
    preferences::Aod,
    shell::{
        lockscreen::{self, SignIn, SignInStatus},
        status::Panel,
        timeline::{Animation, Ease, Transition, progress},
    },
};

const DIM_AFTER_LOCK: Duration = Duration::from_secs(3);
const DIM_AFTER_BOOT: Duration = Duration::from_secs(30);
const DIM_AFTER_INPUT: Duration = Duration::from_secs(3);
const DIM_AFTER_PASSWORD_INPUT: Duration = Duration::from_secs(18);
const DIM_DURATION: Duration = Duration::from_millis(850);
const WAKE_DURATION: Duration = Duration::from_millis(360);
const DOUBLE_CLICK_INTERVAL: Duration = Duration::from_millis(400);
const DOUBLE_CLICK_RADIUS: f64 = 16.0;
const SIGN_DURATION: Duration = Duration::from_millis(310);
const UNLOCK_DURATION: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LockInput {
    Ignore,
    Cancel,
    WakeOnly,
    Open,
    Insert(char),
    Backspace,
    Submit,
}

fn lock_input(
    ambient: bool,
    signing_in: bool,
    symbol: u32,
    character: Option<char>,
    shortcut: bool,
) -> LockInput {
    // Consume the first key used to wake an ambient display, including
    // navigation and modifier keys. It must never reach the password field
    // even if other modifiers are being held.
    if ambient {
        return LockInput::WakeOnly;
    }
    if shortcut {
        return LockInput::Ignore;
    }
    if symbol == keysyms::KEY_Escape {
        return if signing_in {
            LockInput::Cancel
        } else {
            LockInput::Ignore
        };
    }
    let enter = matches!(symbol, keysyms::KEY_Return | keysyms::KEY_KP_Enter);
    let space = character == Some(' ') || symbol == keysyms::KEY_space;
    let backspace = symbol == keysyms::KEY_BackSpace;
    let printable = character.filter(|c| !c.is_control());
    if !enter && !backspace && !space && printable.is_none() {
        return LockInput::Ignore;
    }
    if !signing_in && (enter || space || backspace) {
        return LockInput::Open;
    }
    if enter {
        return LockInput::Submit;
    }
    if backspace {
        return LockInput::Backspace;
    }
    printable.map_or(LockInput::Ignore, LockInput::Insert)
}

// The clock layout is fixed; four masks rotate once per minute.
// Never alternate masks at display refresh frequency.
fn lock_motion_should_reduce(reduce_motion: bool, battery_saver: Option<bool>) -> bool {
    reduce_motion || battery_saver == Some(true)
}

fn aod_phase(elapsed: Duration) -> (i8, i8) {
    const PHASES: [(i8, i8); 4] = [(-1, -1), (1, -1), (1, 1), (-1, 1)];
    PHASES[((elapsed.as_secs() / 60) % PHASES.len() as u64) as usize]
}

struct Idle {
    dim_at: Instant,
    waking: Option<Transition>,
    dim_started: bool,
}

impl Idle {
    fn amount(&self, now: Instant, reduced: bool) -> f64 {
        if now >= self.dim_at {
            return Ease::Smooth.sample(progress(
                now,
                self.dim_at,
                if reduced {
                    Duration::ZERO
                } else {
                    DIM_DURATION
                },
            ));
        }
        if reduced {
            return 0.0;
        }
        self.waking.as_ref().map_or(0.0, |wake| wake.value(now))
    }

    fn wake(&mut self, now: Instant, reduced: bool) {
        let from = self.amount(now, reduced);
        self.dim_at = now + DIM_AFTER_INPUT;
        self.dim_started = false;
        self.waking = (from > 0.0 && !reduced)
            .then(|| Transition::new(from, 0.0, now, WAKE_DURATION, Ease::Out));
    }
}

struct WakeClick {
    at: Instant,
    location: Point<f64, Logical>,
}

impl WakeClick {
    fn follows(&self, previous: &Self) -> bool {
        let movement = self.location - previous.location;
        self.at.duration_since(previous.at) <= DOUBLE_CLICK_INTERVAL
            && movement.x.hypot(movement.y) <= DOUBLE_CLICK_RADIUS
    }
}

pub(super) struct Lock {
    active: bool,
    startup_lock: bool,
    covered_at: Option<Instant>,
    unlocked_at: Option<Instant>,
    idle: Idle,
    wake_click: Option<WakeClick>,
    signing_in: bool,
    sign_motion: Animation,
    aod_shift: (i8, i8),
    ambient_blank: bool,
    password: Password,
    user: String,
    status: SignInStatus,
    auth_job: Option<Child>,
    poweroff: Option<Child>,
}

impl Lock {
    pub fn new() -> Self {
        Self {
            active: false,
            startup_lock: false,
            covered_at: None,
            unlocked_at: None,
            idle: Idle {
                dim_at: Instant::now(),
                waking: None,
                dim_started: false,
            },
            wake_click: None,
            signing_in: false,
            sign_motion: Animation::default(),
            aod_shift: (0, 0),
            ambient_blank: false,
            password: Password::default(),
            user: vte4::gtk::glib::user_name().to_string_lossy().into_owned(),
            status: SignInStatus::Ready,
            auth_job: None,
            poweroff: None,
        }
    }

    fn sign_amount(&self, now: Instant) -> f64 {
        self.sign_motion.value(now)
    }

    fn show_sign_in(&mut self, visible: bool, now: Instant, reduced: bool) {
        let duration = if reduced {
            Duration::ZERO
        } else {
            SIGN_DURATION
        };
        self.sign_motion
            .retarget(f64::from(visible), now, duration, Ease::Out);
        self.signing_in = visible;
        if !visible {
            self.password.clear();
            self.status = SignInStatus::Ready;
        }
    }
}

pub(super) fn local_password_missing() -> bool {
    let Ok(result) = Command::new("passwd").arg("-S").env("LC_ALL", "C").output() else {
        return false;
    };
    result.status.success()
        && String::from_utf8_lossy(&result.stdout)
            .split_whitespace()
            .nth(1)
            .is_some_and(|status| matches!(status, "L" | "NP"))
}

impl State {
    // Native startup must enter the same authenticated locker as manual lock.
    // Never create an unusable password screen for unconfigured accounts.
    pub(crate) fn start_boot_locker(&mut self) -> io::Result<()> {
        if local_password_missing() {
            return Err(io::Error::other(
                "Set a local Debian password before starting the Vantage native session",
            ));
        }
        self.start_locker()?;
        self.lock.startup_lock = true;
        self.lock.idle.dim_at = Instant::now() + DIM_AFTER_BOOT;
        Ok(())
    }

    pub(super) fn start_locker(&mut self) -> io::Result<()> {
        if self.lock_active() {
            return Ok(());
        }
        if !std::path::Path::new(SERVICE_PATH).is_file() {
            return Err(io::Error::new(io::ErrorKind::NotFound, SERVICE_PATH));
        }
        self.workspace_swipe.cancel();
        self.overview_pinch.cancel();
        self.lock.active = true;
        self.lock.ambient_blank = false;
        self.lock.startup_lock = false;
        self.lock.idle.dim_at = Instant::now() + DIM_AFTER_LOCK;
        self.close_event = None;
        self.notifications.borrow_mut().set_private(true);
        self.notification_hits = Default::default();
        self.lock.covered_at = None;
        self.lock.unlocked_at = None;
        self.lock.wake_click = None;
        self.lock.aod_shift = (0, 0);
        self.lock.show_sign_in(false, Instant::now(), true);
        if self.overview.open {
            self.toggle_overview();
        }
        self.status_panel = Panel::Closed;
        self.status_focus = None;
        self.panel_swipe = None;
        self.close_tray_menu();
        self.super_pending = false;
        self.taskbar_revealed = false;
        self.dock_pressed = None;
        self.status_slider = None;
        self.dock_menu = None;
        self.minimize_motion.clear();
        self.placement_motion.clear();
        self.minimize_anchors.clear();
        self.dock_menu_press = None;
        self.dock_right_pressed = false;
        self.status_pressed = None;
        self.dragged_window = None;
        self.finish_resize();
        let keyboard = self.keyboard.clone();
        keyboard.unset_grab(self);
        self.focus_window(None);
        let pointer = self.pointer.clone();
        let serial = SERIAL_COUNTER.next_serial();
        pointer.unset_grab(self, serial, 0);
        pointer.motion(
            self,
            None,
            &MotionEvent {
                location: pointer.current_location(),
                serial,
                time: 0,
            },
        );
        pointer.frame(self);
        self.redraw = true;
        Ok(())
    }

    pub(super) fn check_locker(&mut self) {
        if let Some(job) = &mut self.lock.auth_job {
            let result = match job.try_wait() {
                Ok(None) => None,
                Ok(Some(status)) => Some(status.code()),
                Err(error) => {
                    eprintln!("Could not wait for lock authentication: {error}");
                    let _ = job.kill();
                    let _ = job.wait();
                    Some(None)
                }
            };
            if let Some(result) = result {
                self.lock.auth_job = None;
                match result {
                    Some(0) => self.unlock_session(),
                    Some(1) => self.lock.status = SignInStatus::Incorrect,
                    _ => self.lock.status = SignInStatus::Unavailable,
                }
                self.redraw = true;
            }
        }
        if let Some(job) = &mut self.lock.poweroff
            && let Ok(Some(status)) = job.try_wait()
        {
            self.lock.poweroff = None;
            if !status.success() {
                self.poweroff_failed();
            }
        }
        if self.lock_active() && self.lock.covered_at.is_some() {
            let now = Instant::now();
            if now >= self.lock.idle.dim_at && !self.lock.idle.dim_started {
                self.lock.idle.dim_started = true;
                let reduced = self.lock_motion_reduced();
                self.lock.show_sign_in(false, now, reduced);
                self.redraw = true;
            }
            let elapsed = now.saturating_duration_since(self.lock.idle.dim_at);
            let ambient_blank = self.lock_is_ambient(now)
                && self.appearance.aod_timing.hides_glance(
                    self.status
                        .local_minutes
                        .map(|minutes| (minutes / 60) as u8),
                    elapsed.as_secs(),
                );
            if self.lock.ambient_blank != ambient_blank {
                self.lock.ambient_blank = ambient_blank;
                self.redraw = true;
            }
            let phase = if !ambient_blank
                && self.appearance.aod_pixel_shift
                && self.appearance.aod != Aod::Off
                && !self.lock.signing_in
                && self.lock.idle.amount(now, self.lock_motion_reduced()) >= 1.0
            {
                aod_phase(elapsed)
            } else {
                (0, 0)
            };
            if self.lock.aod_shift != phase {
                self.lock.aod_shift = phase;
                self.redraw = true;
            }
        }
    }

    pub(super) fn shutdown(&mut self) {
        if self.lock.poweroff.is_some() {
            return;
        }
        self.status_panel = Panel::Closed;
        match Command::new("systemctl")
            .args(["--no-ask-password", "--check-inhibitors=yes", "poweroff"])
            .spawn()
        {
            Ok(job) => self.lock.poweroff = Some(job),
            Err(error) => {
                eprintln!("Could not shut down: {error}");
                self.poweroff_failed();
            }
        }
    }

    fn poweroff_failed(&mut self) {
        self.status_error = Some("Shutdown was blocked or denied.");
        if !self.lock_active() {
            self.status_panel = Panel::Power;
        }
        self.redraw = true;
    }

    pub fn lock_active(&self) -> bool {
        self.lock.active
    }

    fn lock_motion_reduced(&self) -> bool {
        lock_motion_should_reduce(
            self.appearance.reduce_motion,
            self.control_snapshot.battery_saver,
        )
    }

    pub fn lock_amounts(&self, now: Instant) -> (f32, f32, f32) {
        let reduced = self.lock_motion_reduced();
        let reveal = self.lock.covered_at.map_or(0.0, |start| {
            Ease::Out.sample(progress(
                now,
                start,
                if reduced {
                    Duration::ZERO
                } else {
                    WAKE_DURATION
                },
            ))
        });
        let dim = if self.appearance.aod == Aod::Off {
            0.0
        } else {
            self.lock.idle.amount(now, reduced)
        };
        let sign = if reduced {
            f64::from(self.lock.signing_in)
        } else {
            self.lock.sign_amount(now)
        };
        (reveal as f32, dim as f32, sign as f32)
    }

    pub fn lock_animating(&self, now: Instant) -> bool {
        let (reveal, dim, _) = self.lock_amounts(now);
        self.lock.covered_at.is_some()
            && ((reveal < 1.0 && !self.lock_motion_reduced())
                || (dim > 0.0 && dim < 1.0)
                || self.lock.sign_motion.is_animating())
    }

    pub fn finish_lock_frame(&mut self, now: Instant) {
        if self.lock_motion_reduced() {
            self.lock.sign_motion.settle();
        } else {
            self.lock.sign_motion.finish_frame(now);
        }
    }

    pub fn unlock_amount(&self, now: Instant) -> f32 {
        if self.lock_motion_reduced() {
            return 0.0;
        }
        self.lock.unlocked_at.map_or(0.0, |start| {
            (1.0 - Ease::Out.sample(progress(now, start, UNLOCK_DURATION))) as f32
        })
    }

    pub fn lock_sign_in(&self) -> SignIn<'_> {
        let keyboard = self.keyboard.clone();
        SignIn {
            user: &self.lock.user,
            dots: self.lock.password.len().min(28),
            status: if self.lock.auth_job.is_some() {
                SignInStatus::Checking
            } else {
                self.lock.status
            },
            caps_lock: keyboard.modifier_state().caps_lock,
        }
    }

    fn lock_is_ambient(&self, now: Instant) -> bool {
        self.appearance.aod != Aod::Off && now >= self.lock.idle.dim_at
    }

    pub fn lock_ambient_blank(&self) -> bool {
        self.lock.ambient_blank
    }

    pub fn lock_raster_shift(&self) -> (i8, i8) {
        if self.appearance.aod_pixel_shift && self.appearance.aod != Aod::Off {
            self.lock.aod_shift
        } else {
            (0, 0)
        }
    }

    fn wake_lock_screen(&mut self, now: Instant) {
        let reduced = self.lock_motion_reduced();
        self.lock.ambient_blank = false;
        self.lock.wake_click = None;
        self.lock.aod_shift = (0, 0);
        self.lock.idle.wake(now, reduced);
        self.lock.show_sign_in(false, now, reduced);
        self.redraw = true;
    }

    fn show_lock_sign_in(&mut self, now: Instant) {
        let reduced = self.lock_motion_reduced();
        self.lock.wake_click = None;
        self.lock.aod_shift = (0, 0);
        self.lock.idle.wake(now, reduced);
        self.lock.idle.dim_at = now + DIM_AFTER_PASSWORD_INPUT;
        self.lock.show_sign_in(true, now, reduced);
        self.redraw = true;
    }

    pub(super) fn lock_key(&mut self, symbol: u32, character: Option<char>, shortcut: bool) {
        if self.lock.covered_at.is_none() || self.lock.auth_job.is_some() {
            return;
        }
        let now = Instant::now();
        match lock_input(
            self.lock_is_ambient(now),
            self.lock.signing_in,
            symbol,
            character,
            shortcut,
        ) {
            LockInput::Ignore => {
                // Caps Lock can update the existing sign-in indicator without waking AOD.
                self.redraw |= self.lock.signing_in && symbol == keysyms::KEY_Caps_Lock;
            }
            LockInput::Cancel | LockInput::WakeOnly => self.wake_lock_screen(now),
            LockInput::Open => self.show_lock_sign_in(now),
            LockInput::Insert(character) => {
                self.show_lock_sign_in(now);
                self.lock.status = SignInStatus::Ready;
                self.lock.password.push(character);
            }
            LockInput::Backspace => {
                self.show_lock_sign_in(now);
                self.lock.password.pop();
            }
            LockInput::Submit => {
                self.show_lock_sign_in(now);
                self.submit_password();
            }
        }
    }

    pub(super) fn lock_click(&mut self) {
        if self.lock.covered_at.is_none() {
            return;
        }
        let now = Instant::now();
        if self.lock.ambient_blank {
            self.wake_lock_screen(now);
            return;
        }
        if self.lock_is_ambient(now) {
            let click = WakeClick {
                at: now,
                location: self.pointer.current_location(),
            };
            if self
                .lock
                .wake_click
                .take()
                .is_some_and(|previous| click.follows(&previous))
            {
                self.wake_lock_screen(now);
            } else {
                self.lock.wake_click = Some(click);
            }
            return;
        }
        if self.lock.signing_in
            && self.lock_amounts(now).2 >= 1.0
            && let Some(mode) = self.output.current_mode()
            && lockscreen::submit_contains(
                mode.size.w,
                mode.size.h,
                self.pointer.current_location(),
            )
        {
            self.submit_password();
        }
        self.show_lock_sign_in(now);
    }

    pub(super) fn cancel_lock_pointer_wake(&mut self) {
        self.lock.wake_click = None;
    }

    pub(super) fn lock_pointer_moved(&mut self) {
        self.redraw |= self.lock.signing_in;
    }

    fn submit_password(&mut self) {
        if self.lock.auth_job.is_none() && self.lock.password.len() > 0 {
            match self.lock.password.submit() {
                Ok(job) => self.lock.auth_job = Some(job),
                Err(error) => {
                    eprintln!("Could not start lock authentication: {error}");
                    self.lock.status = SignInStatus::Unavailable;
                }
            }
        }
    }

    pub(super) fn lock_frame_presented(&mut self) {
        if self.lock.active && self.lock.covered_at.is_none() {
            let now = Instant::now();
            self.lock.covered_at = Some(now);
            self.lock.idle = Idle {
                dim_at: now
                    + if self.lock.startup_lock {
                        DIM_AFTER_BOOT
                    } else {
                        DIM_AFTER_LOCK
                    },
                waking: None,
                dim_started: false,
            };
            self.redraw = true;
        }
    }

    fn unlock_session(&mut self) {
        self.lock.active = false;
        self.lock.startup_lock = false;
        self.last_activity = Instant::now();
        self.lock.unlocked_at = Some(Instant::now());
        self.lock.show_sign_in(false, Instant::now(), true);
        self.focus_last_window();
        self.redraw = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_saver_reduces_lock_motion_without_requiring_accessibility_mode() {
        assert!(!lock_motion_should_reduce(false, None));
        assert!(!lock_motion_should_reduce(false, Some(false)));
        assert!(lock_motion_should_reduce(false, Some(true)));
        assert!(lock_motion_should_reduce(true, Some(false)));
    }

    #[test]
    fn lock_keys_distinguish_ambient_wake_and_password_entry() {
        assert_eq!(
            lock_input(true, false, 97, Some('a'), false),
            LockInput::WakeOnly
        );
        assert_eq!(
            lock_input(false, false, 97, Some('a'), false),
            LockInput::Insert('a')
        );
        assert_eq!(
            lock_input(false, false, keysyms::KEY_Return, None, false),
            LockInput::Open
        );
        assert_eq!(
            lock_input(false, false, keysyms::KEY_space, Some(' '), false),
            LockInput::Open
        );
        assert_eq!(
            lock_input(false, true, keysyms::KEY_space, Some(' '), false),
            LockInput::Insert(' ')
        );
        assert_eq!(
            lock_input(false, true, keysyms::KEY_Return, None, false),
            LockInput::Submit
        );
        for symbol in [
            keysyms::KEY_Shift_L,
            keysyms::KEY_Left,
            keysyms::KEY_Tab,
            keysyms::KEY_Caps_Lock,
            keysyms::KEY_F1,
            keysyms::KEY_Escape,
        ] {
            assert_eq!(
                lock_input(true, false, symbol, None, false),
                LockInput::WakeOnly
            );
        }
        assert_eq!(
            lock_input(false, false, keysyms::KEY_Left, None, false),
            LockInput::Ignore
        );
        assert_eq!(
            lock_input(true, false, 97, Some('a'), true),
            LockInput::WakeOnly
        );
        assert_eq!(
            lock_input(false, true, 97, Some('a'), true),
            LockInput::Ignore
        );
        assert_eq!(
            lock_input(false, true, keysyms::KEY_Escape, None, false),
            LockInput::Cancel
        );
    }

    #[test]
    fn aod_phase_is_bounded_balanced_and_changes_once_per_minute() {
        let phases = [0, 60, 120, 180].map(|s| aod_phase(Duration::from_secs(s)));
        assert_eq!(phases.iter().map(|p| i32::from(p.0)).sum::<i32>(), 0);
        assert_eq!(phases.iter().map(|p| i32::from(p.1)).sum::<i32>(), 0);
        assert_eq!(aod_phase(Duration::from_secs(59)), phases[0]);
        assert_eq!(aod_phase(Duration::from_secs(60)), phases[1]);
        assert_eq!(aod_phase(Duration::from_secs(240)), phases[0]);
    }

    #[test]
    fn double_click_requires_close_presses_in_time_and_space() {
        let at = Instant::now();
        let first = WakeClick {
            at,
            location: (25.0, 25.0).into(),
        };
        let second = |delay, location| WakeClick {
            at: at + delay,
            location,
        };
        assert!(second(DOUBLE_CLICK_INTERVAL, (31.0, 30.0).into()).follows(&first));
        assert!(!second(DOUBLE_CLICK_INTERVAL * 2, first.location).follows(&first));
        assert!(!second(DOUBLE_CLICK_INTERVAL, (50.0, 25.0).into()).follows(&first));
    }

    #[test]
    fn waking_reverses_the_current_dim_and_resets_the_deadline() {
        let dim_at = Instant::now();
        let mut idle = Idle {
            dim_at,
            waking: None,
            dim_started: true,
        };
        let interrupted_at = dim_at + DIM_DURATION / 2;
        assert_eq!(idle.amount(interrupted_at, false), 0.5);
        idle.wake(interrupted_at, false);
        assert_eq!(idle.amount(interrupted_at, false), 0.5);
        assert_eq!(idle.amount(interrupted_at + WAKE_DURATION, false), 0.0);
        assert_eq!(idle.amount(interrupted_at + DIM_AFTER_INPUT, true), 1.0);
        assert!(!idle.dim_started);
    }
}
