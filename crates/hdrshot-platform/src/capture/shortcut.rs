//! Keyboard shortcuts for screenshots: any key with Ctrl, Alt, Shift and
//! the Windows key, written like "Ctrl+Shift+PrtScn". [`record`] learns one
//! from the keys the user presses.

use std::fmt;
use std::str::FromStr;

/// A keyboard shortcut that works from any app, or none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(from = "Saved", into = "Saved"))]
pub struct Shortcut {
    /// [`CTRL`], [`ALT`], [`SHIFT`] and [`WIN`].
    modifiers: u8,
    /// Windows' virtual key code; 0 for no shortcut.
    key: u16,
}

const CTRL: u8 = 1;
const ALT: u8 = 2;
const SHIFT: u8 = 4;
const WIN: u8 = 8;

/// The modifiers and their names, in the order Windows writes them.
const MODIFIERS: [(u8, &str); 4] = [(WIN, "Win"), (CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift")];

const PRINT_SCREEN: u16 = 0x2c;
const PAUSE: u16 = 0x13;
const SCROLL_LOCK: u16 = 0x91;
/// What Windows sends for Pause while Ctrl is held.
#[cfg(windows)]
const CTRL_PAUSE: u16 = 0x03;
const F1: u16 = 0x70;
const F4: u16 = 0x73;
const F12: u16 = 0x7b;
const F24: u16 = 0x87;
const TAB: u16 = 0x09;
#[cfg(windows)]
const ESCAPE: u16 = 0x1b;

/// The keys besides letters, digits and F1 to F24. Only ones on the same
/// place or with the same name on every keyboard layout.
const KEYS: [(u16, &str); 36] = [
    (PRINT_SCREEN, "PrtScn"),
    (PAUSE, "Pause"),
    (SCROLL_LOCK, "ScrollLock"),
    (0x2d, "Insert"),
    (0x2e, "Delete"),
    (0x24, "Home"),
    (0x23, "End"),
    (0x21, "PageUp"),
    (0x22, "PageDown"),
    (0x26, "Up"),
    (0x28, "Down"),
    (0x25, "Left"),
    (0x27, "Right"),
    (0x20, "Space"),
    (TAB, "Tab"),
    (0x0d, "Enter"),
    (0x08, "Backspace"),
    (0xbb, "Plus"),
    (0xbd, "Minus"),
    (0xbc, "Comma"),
    (0xbe, "Period"),
    (0x60, "Num0"),
    (0x61, "Num1"),
    (0x62, "Num2"),
    (0x63, "Num3"),
    (0x64, "Num4"),
    (0x65, "Num5"),
    (0x66, "Num6"),
    (0x67, "Num7"),
    (0x68, "Num8"),
    (0x69, "Num9"),
    (0x6a, "NumMultiply"),
    (0x6b, "NumAdd"),
    (0x6d, "NumSubtract"),
    (0x6e, "NumDecimal"),
    (0x6f, "NumDivide"),
];

/// Other spellings read.
const ALIASES: [(&str, &str); 10] = [
    ("printscreen", "PrtScn"),
    ("prtsc", "PrtScn"),
    ("print", "PrtScn"),
    ("ins", "Insert"),
    ("del", "Delete"),
    ("pgup", "PageUp"),
    ("pgdn", "PageDown"),
    ("return", "Enter"),
    ("break", "Pause"),
    ("scroll", "ScrollLock"),
];

/// Shortcuts nearly every app uses for something else, which would stop
/// working everywhere: registering one takes it away from all apps.
const IN_USE: [(u8, u16); 10] = [
    (CTRL, b'A' as u16),
    (CTRL, b'C' as u16),
    (CTRL, b'F' as u16),
    (CTRL, b'S' as u16),
    (CTRL, b'V' as u16),
    (CTRL, b'X' as u16),
    (CTRL, b'Y' as u16),
    (CTRL, b'Z' as u16),
    (ALT, F4),
    (ALT, TAB),
];

impl Shortcut {
    /// No shortcut.
    pub const OFF: Self = Self::new(0, 0);
    pub const CTRL_SHIFT_PRTSCN: Self = Self::new(CTRL | SHIFT, PRINT_SCREEN);
    pub const CTRL_PRTSCN: Self = Self::new(CTRL, PRINT_SCREEN);
    pub const SHIFT_PRTSCN: Self = Self::new(SHIFT, PRINT_SCREEN);
    pub const CTRL_ALT_PRTSCN: Self = Self::new(CTRL | ALT, PRINT_SCREEN);

    /// The shortcuts offered to choose from without pressing keys.
    pub const PRESETS: [Self; 4] = [
        Self::CTRL_SHIFT_PRTSCN,
        Self::CTRL_PRTSCN,
        Self::SHIFT_PRTSCN,
        Self::CTRL_ALT_PRTSCN,
    ];

    const fn new(modifiers: u8, key: u16) -> Self {
        Self { modifiers, key }
    }

    pub fn is_off(self) -> bool {
        self.key == 0
    }

    /// The shortcut of these keys, or why it can't be one.
    fn checked(modifiers: u8, key: u16) -> Result<Self, String> {
        let shortcut = Self::new(modifiers, key);
        if key_name(key).is_none() {
            return Err("This key can't be used in a shortcut".to_owned());
        }
        // Keys that do nothing else while typing.
        let alone = (F1..=F24).contains(&key) || [PRINT_SCREEN, PAUSE, SCROLL_LOCK].contains(&key);
        if !alone && modifiers & (CTRL | ALT | WIN) == 0 {
            return Err(format!(
                "{shortcut} is needed for typing. Add Ctrl, Alt or Win."
            ));
        }
        if modifiers == 0 && key == F12 {
            return Err("Windows keeps F12 for itself. Add Ctrl, Alt or Shift.".to_owned());
        }
        if IN_USE.contains(&(modifiers, key)) {
            return Err(format!(
                "{shortcut} is used by most apps. Choose another shortcut."
            ));
        }
        Ok(shortcut)
    }

    /// The key as `RegisterHotKey` takes it.
    #[cfg(windows)]
    pub(super) fn virtual_key(self) -> u32 {
        u32::from(if self.key == PAUSE && self.modifiers & CTRL != 0 {
            CTRL_PAUSE
        } else {
            self.key
        })
    }

    /// The modifiers as `RegisterHotKey` takes them.
    #[cfg(windows)]
    pub(super) fn hot_key_modifiers(
        self,
    ) -> windows::Win32::UI::Input::KeyboardAndMouse::HOT_KEY_MODIFIERS {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN,
        };
        [
            (CTRL, MOD_CONTROL),
            (ALT, MOD_ALT),
            (SHIFT, MOD_SHIFT),
            (WIN, MOD_WIN),
        ]
        .into_iter()
        .filter(|(bit, _)| self.modifiers & bit != 0)
        .fold(HOT_KEY_MODIFIERS(0), |all, (_, m)| all | m)
    }
}

/// The name of a key a shortcut can have.
fn key_name(key: u16) -> Option<String> {
    if let Some((_, name)) = KEYS.iter().find(|(k, _)| *k == key) {
        return Some((*name).to_owned());
    }
    if (F1..=F24).contains(&key) {
        return Some(format!("F{}", key - F1 + 1));
    }
    // Letters and digits have their character's code.
    u8::try_from(key)
        .ok()
        .filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        .map(|c| char::from(c).to_string())
}

/// The key called `name`, in any case.
fn key_named(name: &str) -> Option<u16> {
    let name = ALIASES
        .iter()
        .find(|(alias, _)| alias.eq_ignore_ascii_case(name))
        .map_or(name, |(_, name)| name);
    if let Some((key, _)) = KEYS.iter().find(|(_, n)| n.eq_ignore_ascii_case(name)) {
        return Some(*key);
    }
    if let [c] = name.as_bytes() {
        return c
            .is_ascii_alphanumeric()
            .then(|| u16::from(c.to_ascii_uppercase()));
    }
    let number: u16 = name.strip_prefix(['f', 'F'])?.parse().ok()?;
    (1..=24).contains(&number).then(|| F1 + number - 1)
}

impl fmt::Display for Shortcut {
    /// "Ctrl+Shift+PrtScn", or "Off".
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_off() {
            return f.write_str("Off");
        }
        for (bit, name) in MODIFIERS {
            if self.modifiers & bit != 0 {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(&key_name(self.key).unwrap_or_default())
    }
}

impl FromStr for Shortcut {
    type Err = String;

    /// Reads "Ctrl+Shift+PrtScn", in any case, in any order and also joined
    /// with "-", or "Off".
    fn from_str(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("off") {
            return Ok(Self::OFF);
        }
        let (mut modifiers, mut key) = (0, None);
        for name in text.split(['+', '-']).map(str::trim) {
            let modifier = match name.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => CTRL,
                "alt" => ALT,
                "shift" => SHIFT,
                "win" | "windows" => WIN,
                _ => 0,
            };
            if modifier != 0 {
                modifiers |= modifier;
                continue;
            }
            let found = key_named(name).ok_or_else(|| {
                format!(
                    "unknown key \"{name}\"; use a letter, a digit, F1 to F24 or {}",
                    KEYS.map(|(_, n)| n).join(", ")
                )
            })?;
            if key.replace(found).is_some() {
                return Err("a shortcut has one key besides Ctrl, Alt, Shift and Win".to_owned());
            }
        }
        let key = key.ok_or("a shortcut needs a key besides Ctrl, Alt, Shift and Win")?;
        Self::checked(modifiers, key)
    }
}

/// How a shortcut is saved in the app's settings: the first ones by name,
/// as versions before 2.12 wrote them and still read them.
#[cfg(feature = "serde")]
#[derive(serde::Serialize, serde::Deserialize)]
enum Saved {
    Off,
    CtrlShiftPrintScreen,
    CtrlPrintScreen,
    ShiftPrintScreen,
    CtrlAltPrintScreen,
    Keys(String),
}

#[cfg(feature = "serde")]
impl From<Shortcut> for Saved {
    fn from(shortcut: Shortcut) -> Self {
        match shortcut {
            Shortcut::OFF => Self::Off,
            Shortcut::CTRL_SHIFT_PRTSCN => Self::CtrlShiftPrintScreen,
            Shortcut::CTRL_PRTSCN => Self::CtrlPrintScreen,
            Shortcut::SHIFT_PRTSCN => Self::ShiftPrintScreen,
            Shortcut::CTRL_ALT_PRTSCN => Self::CtrlAltPrintScreen,
            other => Self::Keys(other.to_string()),
        }
    }
}

#[cfg(feature = "serde")]
impl From<Saved> for Shortcut {
    /// Keys this version can't read are no shortcut, so that they can't
    /// lose the other settings saved with them.
    fn from(saved: Saved) -> Self {
        match saved {
            Saved::Off => Self::OFF,
            Saved::CtrlShiftPrintScreen => Self::CTRL_SHIFT_PRTSCN,
            Saved::CtrlPrintScreen => Self::CTRL_PRTSCN,
            Saved::ShiftPrintScreen => Self::SHIFT_PRTSCN,
            Saved::CtrlAltPrintScreen => Self::CTRL_ALT_PRTSCN,
            Saved::Keys(keys) => keys.parse().unwrap_or(Self::OFF),
        }
    }
}

/// Waits for the user to press a shortcut and returns it, or why those keys
/// can't be one. The keys go nowhere else meanwhile, so a shortcut that is
/// already registered, or Print Screen, does nothing. `None` after
/// `timeout`, when `cancel` is set, on Escape, when another app's window
/// comes to the front, and off Windows.
///
/// Blocks; call it on a thread of its own.
#[cfg_attr(not(windows), allow(unused_variables, reason = "only used on Windows"))]
pub fn record(
    timeout: std::time::Duration,
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<Result<Shortcut, String>> {
    #[cfg(windows)]
    return imp::record(timeout, cancel);
    #[cfg(not(windows))]
    None
}

#[cfg(windows)]
mod imp {
    use std::cell::Cell;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    };
    use windows::Win32::UI::Input::{
        GetRegisteredRawInputDevices, RAWINPUTDEVICE, RIDEV_REMOVE, RegisterRawInputDevices,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetWindowThreadProcessId,
        KBDLLHOOKSTRUCT, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
        SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYUP, WM_SYSKEYUP,
    };
    use windows::core::PCWSTR;

    use super::{ALT, CTRL, CTRL_PAUSE, ESCAPE, PAUSE, SHIFT, Shortcut, WIN};

    /// How often `cancel` and the window in front are checked.
    const CHECK_EVERY_MS: u32 = 20;
    /// How long the key may stay down after it was pressed; its repeats
    /// must not reach Windows, where they would press the new shortcut.
    const RELEASE_WITHIN: Duration = Duration::from_secs(3);
    thread_local! {
        /// The modifiers and the key pressed.
        static PRESSED: Cell<Option<(u8, u16)>> = const { Cell::new(None) };
        static RELEASED: Cell<bool> = const { Cell::new(false) };
        /// Which Windows keys, left and right, are down and kept from
        /// Windows, as one opens the Start menu when pressed alone.
        static WIN_HELD: Cell<[bool; 2]> = const { Cell::new([false; 2]) };
        /// Which of them are down since before recording.
        /// Windows saw them pressed, so it must see them let go of too.
        static WIN_BEFORE: Cell<[bool; 2]> = const { Cell::new([false; 2]) };
    }

    const WIN_KEYS: [VIRTUAL_KEY; 2] = [VK_LWIN, VK_RWIN];

    fn is_down(key: VIRTUAL_KEY) -> bool {
        // SAFETY: only reads; the top bit, the sign, is set while down.
        unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
    }

    fn modifiers_held() -> u8 {
        [
            (VK_CONTROL, CTRL),
            (VK_MENU, ALT),
            (VK_SHIFT, SHIFT),
            (VK_LWIN, WIN),
            (VK_RWIN, WIN),
        ]
        .into_iter()
        .filter(|&(key, _)| is_down(key))
        .fold(
            if WIN_HELD.get().contains(&true) {
                WIN
            } else {
                0
            },
            |all, (_, bit)| all | bit,
        )
    }

    fn is_modifier(key: u16) -> bool {
        // Shift, Ctrl and Alt, either side or not told.
        matches!(key, 0x10..=0x12 | 0xa0..=0xa5)
    }

    unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: Windows passes this struct for code 0 or above.
        let key = (code >= 0).then(|| unsafe { *(lparam.0 as *const KBDLLHOOKSTRUCT) }.vkCode);
        let key = key.and_then(|k| u16::try_from(k).ok());
        let up = matches!(wparam.0 as u32, WM_KEYUP | WM_SYSKEYUP);
        match key {
            Some(key) if WIN_KEYS.iter().any(|win| win.0 == key) => {
                let side = usize::from(key == VK_RWIN.0);
                let (mut held, mut before) = (WIN_HELD.get(), WIN_BEFORE.get());
                if !before[side] && (!up || held[side]) {
                    held[side] = !up;
                    WIN_HELD.set(held);
                    return LRESULT(1);
                }
                before[side] = !up;
                WIN_BEFORE.set(before);
            }
            Some(key) if !is_modifier(key) => {
                let key = if key == CTRL_PAUSE { PAUSE } else { key };
                match PRESSED.get() {
                    // Pressed before recording started, such as the Enter
                    // that started it.
                    None if up => {}
                    None => {
                        PRESSED.set(Some((modifiers_held(), key)));
                        return LRESULT(1);
                    }
                    Some((_, pressed)) => {
                        if up && key == pressed {
                            RELEASED.set(true);
                        }
                        return LRESULT(1);
                    }
                }
            }
            _ => {}
        }
        // SAFETY: passes on what Windows gave.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    /// The process's registration for raw keyboard input, taken back while
    /// this lives: the app's window library makes one, and Windows doesn't
    /// call the keyboard hook of a process in front that has one.
    struct NoRawKeyboard(Option<RAWINPUTDEVICE>);

    impl NoRawKeyboard {
        /// The HID usage of a keyboard: "generic desktop", "keyboard".
        const KEYBOARD: (u16, u16) = (1, 6);
        const SIZE: u32 = size_of::<RAWINPUTDEVICE>() as u32;

        fn begin() -> Self {
            let mut count = 0;
            // SAFETY: asks for the count first, then fills a list that
            // long; the last call takes a plain struct.
            unsafe {
                GetRegisteredRawInputDevices(None, &raw mut count, Self::SIZE);
                let mut devices = vec![RAWINPUTDEVICE::default(); count as usize];
                if devices.is_empty()
                    || GetRegisteredRawInputDevices(
                        Some(devices.as_mut_ptr()),
                        &raw mut count,
                        Self::SIZE,
                    ) == u32::MAX
                {
                    return Self(None);
                }
                let keyboard = devices
                    .into_iter()
                    .find(|d| (d.usUsagePage, d.usUsage) == Self::KEYBOARD);
                if let Some(device) = keyboard {
                    let remove = RAWINPUTDEVICE {
                        dwFlags: RIDEV_REMOVE,
                        hwndTarget: Default::default(),
                        ..device
                    };
                    let _ = RegisterRawInputDevices(&[remove], Self::SIZE);
                }
                Self(keyboard)
            }
        }
    }

    impl Drop for NoRawKeyboard {
        fn drop(&mut self) {
            if let Some(device) = self.0 {
                // SAFETY: registers again what was registered before.
                unsafe {
                    let _ = RegisterRawInputDevices(&[device], Self::SIZE);
                }
            }
        }
    }

    /// Whether the window in front is this process's.
    fn in_front() -> bool {
        let mut process = 0;
        // SAFETY: only reads, into `process`.
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&raw mut process));
            process == GetCurrentProcessId()
        }
    }

    pub(super) fn record(
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Option<Result<Shortcut, String>> {
        PRESSED.set(None);
        RELEASED.set(false);
        WIN_HELD.set([false; 2]);
        let _raw = NoRawKeyboard::begin();
        // SAFETY: the hook runs on this thread while it handles messages
        // below, and is removed before returning.
        let hook = unsafe {
            let module = GetModuleHandleW(PCWSTR::null()).ok()?;
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), Some(HINSTANCE(module.0)), 0)
        };
        let Ok(hook) = hook else {
            return Some(Err("Couldn't listen for keys".to_owned()));
        };
        // The hook only runs once this thread handles messages, below.
        WIN_BEFORE.set(WIN_KEYS.map(is_down));
        let started = Instant::now();
        let mut pressed_at = None;
        loop {
            let mut msg = MSG::default();
            // SAFETY: waits for and handles this thread's own messages.
            unsafe {
                MsgWaitForMultipleObjects(None, false, CHECK_EVERY_MS, QS_ALLINPUT);
                while PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&raw const msg);
                }
            }
            if PRESSED.get().is_some() {
                let at = pressed_at.get_or_insert_with(Instant::now);
                if RELEASED.get() || at.elapsed() >= RELEASE_WITHIN {
                    break;
                }
            } else if cancel.load(Ordering::Relaxed) || started.elapsed() >= timeout || !in_front()
            {
                break;
            }
        }
        // SAFETY: removes the hook set above.
        unsafe {
            let _ = UnhookWindowsHookEx(hook);
        }
        match PRESSED.take()? {
            (0, ESCAPE) => None,
            (modifiers, key) => Some(Shortcut::checked(modifiers, key)),
        }
    }

    #[cfg(test)]
    mod tests {
        use windows::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;

        use super::*;

        const LEFT: u16 = VK_LWIN.0;
        const RIGHT: u16 = VK_RWIN.0;
        const G: u16 = b'G' as u16;

        /// Starts over, with these Windows keys already down.
        fn start(before: [bool; 2]) {
            PRESSED.set(None);
            RELEASED.set(false);
            WIN_HELD.set([false; 2]);
            WIN_BEFORE.set(before);
        }

        /// Whether the hook keeps this key event from Windows.
        fn kept(message: u32, key: u16) -> bool {
            let info = KBDLLHOOKSTRUCT {
                vkCode: key.into(),
                ..Default::default()
            };
            let info = LPARAM(&raw const info as isize);
            // SAFETY: gets a struct like the one from Windows.
            unsafe { hook(0, WPARAM(message as usize), info) == LRESULT(1) }
        }

        fn win_pressed() -> bool {
            PRESSED.get().is_some_and(|(held, _)| held & WIN != 0)
        }

        #[test]
        fn a_windows_key_held_before_is_let_go_of() {
            start([true, false]);
            // Its repeats, then its release, after which it is kept.
            assert!(!kept(WM_KEYDOWN, LEFT));
            assert!(!kept(WM_KEYDOWN, LEFT));
            assert!(!kept(WM_KEYUP, LEFT));
            assert!(kept(WM_KEYDOWN, LEFT));
            assert!(kept(WM_KEYUP, LEFT));
        }

        #[test]
        fn either_windows_key_counts_while_down() {
            start([false; 2]);
            assert!(kept(WM_KEYDOWN, LEFT));
            assert!(kept(WM_KEYDOWN, RIGHT));
            assert!(kept(WM_KEYUP, LEFT));
            assert!(kept(WM_KEYDOWN, G));
            assert!(win_pressed());
            assert!(kept(WM_KEYUP, RIGHT));
            assert!(kept(WM_KEYUP, G));
            assert!(RELEASED.get());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_shortcuts() {
        for (text, label) in [
            // As the command line wrote them before any key could be chosen.
            ("ctrl-shift-prtscn", "Ctrl+Shift+PrtScn"),
            ("ctrl-prtscn", "Ctrl+PrtScn"),
            ("shift-prtscn", "Shift+PrtScn"),
            ("ctrl-alt-prtscn", "Ctrl+Alt+PrtScn"),
            ("off", "Off"),
            ("alt + CTRL + f9", "Ctrl+Alt+F9"),
            ("win+shift+g", "Win+Shift+G"),
            ("F24", "F24"),
            ("PrintScreen", "PrtScn"),
            ("ctrl+7", "Ctrl+7"),
            ("ctrl+num7", "Ctrl+Num7"),
            ("ctrl+plus", "Ctrl+Plus"),
            ("ctrl-minus", "Ctrl+Minus"),
        ] {
            let shortcut: Shortcut = text.parse().unwrap();
            assert_eq!(shortcut.to_string(), label);
            assert_eq!(label.parse(), Ok(shortcut));
        }
        assert_eq!("ctrl-shift-prtscn".parse(), Ok(Shortcut::CTRL_SHIFT_PRTSCN));
    }

    #[test]
    fn every_key_reads_back() {
        for key in 0..=0xff {
            if let Some(name) = key_name(key) {
                assert_eq!(key_named(&name), Some(key), "{name}");
            }
        }
    }

    #[test]
    fn refuses_what_would_get_in_the_way() {
        for text in [
            "", "ctrl", "ctrl+", "a", "shift+a", "space", "insert", "f12", "f25", "f0", "ctrl+c",
            "alt+f4", "ctrl+a+b", "ctrl+ö", "escape",
        ] {
            assert!(text.parse::<Shortcut>().is_err(), "{text}");
        }
        assert!("ctrl+f12".parse::<Shortcut>().is_ok());
        assert!("ctrl+shift+c".parse::<Shortcut>().is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn registers_as_windows_wants() {
        use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_CONTROL, MOD_SHIFT};
        let shortcut = Shortcut::CTRL_SHIFT_PRTSCN;
        assert_eq!(shortcut.hot_key_modifiers(), MOD_CONTROL | MOD_SHIFT);
        assert_eq!(shortcut.virtual_key(), 0x2c);
        let pause: Shortcut = "ctrl+pause".parse().unwrap();
        assert_eq!(pause.virtual_key(), 3);
        let pause: Shortcut = "alt+pause".parse().unwrap();
        assert_eq!(pause.virtual_key(), 0x13);
    }
}
