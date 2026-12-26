//! A screenshot shortcut on a game controller: a combination of buttons,
//! such as holding View and pressing RB, that works while a game is in
//! front. Windows reads Xbox controllers and most others for PC through
//! XInput; PlayStation controllers work through Steam Input and similar
//! tools. The Xbox button itself is kept by Windows for Game Bar.

use std::fmt;
use std::str::FromStr;

/// A set of controller buttons, as XInput numbers them. The triggers,
/// which XInput reads as how far they are pulled, are two more buttons in
/// bits it leaves free.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Buttons(pub u16);

/// Each button's bit and name, in the order names list them.
const NAMES: [(u16, &str); 16] = [
    (0x0020, "View"),
    (0x0010, "Menu"),
    (0x0100, "LB"),
    (0x0200, "RB"),
    (LT, "LT"),
    (RT, "RT"),
    (0x1000, "A"),
    (0x2000, "B"),
    (0x4000, "X"),
    (0x8000, "Y"),
    (0x0040, "LS"),
    (0x0080, "RS"),
    (0x0001, "Up"),
    (0x0002, "Down"),
    (0x0004, "Left"),
    (0x0008, "Right"),
];

/// The triggers' bits.
const LT: u16 = 0x0400;
const RT: u16 = 0x0800;

impl Buttons {
    /// No shortcut on the controller.
    pub const OFF: Self = Self(0);
    /// The default: hold View, then press RB.
    pub const DEFAULT: Self = Self(0x0020 | 0x0200);
    /// The fewest and most buttons a shortcut has. One alone would fire
    /// while playing.
    pub const MIN: u32 = 2;
    pub const MAX: u32 = 3;

    pub fn is_off(self) -> bool {
        self.0 == 0
    }

    pub fn count(self) -> u32 {
        self.0.count_ones()
    }

    /// Whether all of `self` are held in `held`.
    pub fn held_in(self, held: Self) -> bool {
        !self.is_off() && held.0 & self.0 == self.0
    }

    /// The buttons that are held, from what XInput reads: the button bits
    /// and both triggers, which count as pressed when pulled halfway.
    pub fn from_state(buttons: u16, left_trigger: u8, right_trigger: u8) -> Self {
        let mut bits = buttons & !(LT | RT);
        if left_trigger >= 128 {
            bits |= LT;
        }
        if right_trigger >= 128 {
            bits |= RT;
        }
        Self(bits)
    }
}

impl fmt::Display for Buttons {
    /// "View+RB", or "Off".
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_off() {
            return f.write_str("Off");
        }
        let names: Vec<&str> = NAMES
            .iter()
            .filter(|(bit, _)| self.0 & bit != 0)
            .map(|(_, name)| *name)
            .collect();
        f.write_str(&names.join("+"))
    }
}

impl FromStr for Buttons {
    type Err = String;

    /// Reads "View+RB" (in any case, also with spaces, and "Back" and
    /// "Start" for View and Menu), or "Off".
    fn from_str(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("off") {
            return Ok(Self::OFF);
        }
        let mut bits = 0u16;
        for name in text.split('+').map(str::trim) {
            let name = match name.to_ascii_lowercase().as_str() {
                "back" => "view".to_owned(),
                "start" => "menu".to_owned(),
                other => other.to_owned(),
            };
            let Some((bit, _)) = NAMES.iter().find(|(_, n)| n.eq_ignore_ascii_case(&name)) else {
                return Err(format!(
                    "unknown button \"{name}\"; use {}",
                    NAMES.map(|(_, n)| n).join(", ")
                ));
            };
            bits |= bit;
        }
        let buttons = Self(bits);
        if !(Self::MIN..=Self::MAX).contains(&buttons.count()) {
            return Err(format!(
                "a controller shortcut is {} to {} buttons joined with +, such as View+RB, \
                 or off",
                Self::MIN,
                Self::MAX
            ));
        }
        Ok(buttons)
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for Buttons {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for Buttons {
    /// Never fails on the text, so that a shortcut saved by another version
    /// can't lose the other settings saved with it: one it can't read is
    /// the default.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(text.parse().unwrap_or(Self::DEFAULT))
    }
}

/// Says when a shortcut is pressed, from what a controller holds each time
/// it is read: once as the last of its buttons goes down, not again until
/// it is let go.
#[derive(Debug, Default)]
pub struct Trigger {
    held: bool,
}

impl Trigger {
    /// Whether `shortcut` was just pressed, now that `now` are held.
    pub fn feed(&mut self, shortcut: Buttons, now: Buttons) -> bool {
        let held = shortcut.held_in(now);
        let pressed = held && !self.held;
        self.held = held;
        pressed
    }
}

/// Learns a shortcut from the buttons the user presses: all buttons held
/// together, once they are all let go. Presses with fewer than
/// [`Buttons::MIN`] buttons are ignored, more than [`Buttons::MAX`] too.
#[derive(Debug, Default)]
pub struct Recorder {
    /// Whether the buttons held when recording started were let go.
    ready: bool,
    /// The buttons held together in this press.
    most: u16,
}

impl Recorder {
    /// The shortcut, once one was pressed and let go, now that `now` are
    /// held.
    pub fn feed(&mut self, now: Buttons) -> Option<Buttons> {
        if !self.ready {
            // Buttons still held from before don't count.
            self.ready = now.is_off();
            return None;
        }
        if !now.is_off() {
            self.most |= now.0;
            return None;
        }
        let pressed = Buttons(std::mem::take(&mut self.most));
        (Buttons::MIN..=Buttons::MAX)
            .contains(&pressed.count())
            .then_some(pressed)
    }
}

/// Reads the controllers on a thread of its own and calls a function each
/// time the shortcut is pressed on any of them, until dropped.
pub struct Listener {
    #[cfg(windows)]
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    #[cfg(windows)]
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Listener {
    /// Calls `press` on the listener's thread each time `shortcut` is
    /// pressed. Fails off Windows or without a shortcut.
    #[cfg_attr(not(windows), allow(unused_variables, reason = "only used on Windows"))]
    pub fn start(shortcut: Buttons, press: impl FnMut() + Send + 'static) -> Result<Self, String> {
        if shortcut.is_off() {
            return Err("No controller shortcut".to_owned());
        }
        #[cfg(windows)]
        {
            use std::sync::Arc;
            use std::sync::atomic::AtomicBool;
            let stop = Arc::new(AtomicBool::new(false));
            let thread = imp::listen(shortcut, stop.clone(), press);
            Ok(Self {
                stop,
                thread: Some(thread),
            })
        }
        #[cfg(not(windows))]
        Err(super::NOT_SUPPORTED.to_owned())
    }
}

#[cfg(windows)]
impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Waits for the user to press a combination of buttons on a controller
/// and let go, and returns it (see [`Recorder`]). `None` after `timeout`
/// or once `cancel` is set, and off Windows.
#[cfg_attr(not(windows), allow(unused_variables, reason = "only used on Windows"))]
pub fn record(
    timeout: std::time::Duration,
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<Buttons> {
    #[cfg(windows)]
    return imp::record(timeout, cancel);
    #[cfg(not(windows))]
    None
}

#[cfg(windows)]
mod imp {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use windows::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};

    use super::{Buttons, Recorder, Trigger};

    /// XInput reads up to four controllers.
    const PADS: u32 = 4;
    /// How often connected controllers are read: about once a frame.
    const READ_EVERY: Duration = Duration::from_millis(16);
    /// How often a free slot is checked for a new controller. Reading one
    /// with nothing there is slow, so not every time.
    const LOOK_EVERY: Duration = Duration::from_secs(2);

    /// What a slot's controller holds; `None` with no controller there.
    fn read(pad: u32) -> Option<Buttons> {
        let mut state = XINPUT_STATE::default();
        // SAFETY: fills the struct passed.
        // Anything but success, usually "not connected".
        if unsafe { XInputGetState(pad, &raw mut state) } != 0 {
            return None;
        }
        let g = state.Gamepad;
        Some(Buttons::from_state(
            g.wButtons.0,
            g.bLeftTrigger,
            g.bRightTrigger,
        ))
    }

    /// Reads all controllers until `stop` is set or `seen` returns `true`,
    /// giving `seen` what each holds (nothing for a slot without one).
    /// Slots without a controller are only looked at now and then.
    fn poll(stop: &AtomicBool, mut seen: impl FnMut(usize, Buttons) -> bool) {
        let mut connected = [true; PADS as usize];
        let mut looked = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            let look = looked.elapsed() >= LOOK_EVERY;
            if look {
                looked = Instant::now();
            }
            for pad in 0..PADS {
                let i = pad as usize;
                if !connected[i] && !look {
                    continue;
                }
                let held = read(pad);
                connected[i] = held.is_some();
                if seen(i, held.unwrap_or_default()) {
                    return;
                }
            }
            std::thread::sleep(READ_EVERY);
        }
    }

    pub(super) fn listen(
        shortcut: Buttons,
        stop: Arc<AtomicBool>,
        mut press: impl FnMut() + Send + 'static,
    ) -> JoinHandle<()> {
        std::thread::spawn(move || {
            let mut triggers: [Trigger; PADS as usize] = Default::default();
            poll(&stop, |pad, held| {
                if triggers[pad].feed(shortcut, held) {
                    press();
                }
                false
            });
        })
    }

    pub(super) fn record(timeout: Duration, cancel: &AtomicBool) -> Option<Buttons> {
        let start = Instant::now();
        let mut recorders: [Recorder; PADS as usize] = Default::default();
        let mut found = None;
        let stop = AtomicBool::new(false);
        poll(&stop, |pad, held| {
            if cancel.load(Ordering::Relaxed) || start.elapsed() >= timeout {
                return true;
            }
            found = recorders[pad].feed(held);
            found.is_some()
        });
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(text: &str) -> Buttons {
        text.parse().unwrap()
    }

    #[test]
    fn names_both_ways() {
        assert_eq!(Buttons::DEFAULT.to_string(), "View+RB");
        assert_eq!(b("view+rb"), Buttons::DEFAULT);
        assert_eq!(b(" RB + View "), Buttons::DEFAULT);
        assert_eq!(b("Back+RB"), Buttons::DEFAULT);
        assert_eq!(b("LT+RT+Y").to_string(), "LT+RT+Y");
        assert_eq!(b("Start+A").to_string(), "Menu+A");
        assert_eq!(b("off"), Buttons::OFF);
        assert_eq!(Buttons::OFF.to_string(), "Off");
        assert!("A".parse::<Buttons>().is_err());
        assert!("A+B+X+Y".parse::<Buttons>().is_err());
        assert!("View+Home".parse::<Buttons>().is_err());
        assert!("".parse::<Buttons>().is_err());
    }

    #[test]
    fn triggers_count_when_pulled_halfway() {
        assert_eq!(Buttons::from_state(0x0020, 127, 128), b("View+RT"));
        // Bits XInput might set in those places are not the triggers.
        assert_eq!(Buttons::from_state(0x0c00, 0, 0), Buttons::OFF);
    }

    #[test]
    fn fires_once_per_press_whatever_the_order() {
        let mut t = Trigger::default();
        let shortcut = Buttons::DEFAULT;
        assert!(!t.feed(shortcut, b("View+A")));
        assert!(t.feed(shortcut, b("View+RB+A")));
        assert!(!t.feed(shortcut, b("View+RB+A")));
        assert!(!t.feed(shortcut, b("RB+A")));
        assert!(t.feed(shortcut, b("View+RB")));
        assert!(!t.feed(shortcut, Buttons::OFF));
        assert!(!t.feed(Buttons::OFF, Buttons::OFF));
    }

    #[test]
    fn records_the_buttons_held_together() {
        let mut r = Recorder::default();
        // Still held from before: waits until let go.
        assert_eq!(r.feed(b("A+B")), None);
        assert_eq!(r.feed(Buttons::OFF), None);
        // One button alone doesn't count.
        assert_eq!(r.feed(Buttons(0x1000)), None);
        assert_eq!(r.feed(Buttons::OFF), None);
        assert_eq!(r.feed(Buttons(0x0020)), None);
        assert_eq!(r.feed(b("View+RB")), None);
        assert_eq!(r.feed(Buttons(0x0200)), None);
        assert_eq!(r.feed(Buttons::OFF), Some(Buttons::DEFAULT));
        // Too many don't either.
        assert_eq!(r.feed(b("A+B+X")), None);
        assert_eq!(r.feed(Buttons(0xf000)), None);
        assert_eq!(r.feed(Buttons::OFF), None);
    }
}
