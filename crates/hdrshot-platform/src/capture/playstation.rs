//! Reads PlayStation controllers, which Windows doesn't offer through
//! XInput, from their own reports: DualShock 4, DualSense and DualSense
//! Edge, by cable, Bluetooth or Sony's wireless adapter. Only reads, apart
//! from asking an Edge on Bluetooth for its full reports (see
//! [`imp::Pads::look`]), so games keep the controller to themselves.

// Only screenshots, which need Windows, read controllers.
#![cfg_attr(not(windows), allow(dead_code, reason = "only used on Windows"))]

use super::controller::Buttons;

/// A kind of controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Model {
    DualShock4,
    DualSense,
    Edge,
}

impl Model {
    /// The controller a HID device's path is for, which holds Sony's vendor
    /// number, 054C, and the product's: `vid_054c&pid_0ce6` by cable,
    /// `vid&0002054c_pid&0ce6` by Bluetooth.
    pub(super) fn of_path(path: &str) -> Option<Self> {
        let path = path.to_ascii_lowercase();
        let (_, after) = path.split_once("054c")?;
        let (_, product) = after.split_once("pid")?;
        match product.get(1..5)? {
            "05c4" | "09cc" | "0ba0" => Some(Self::DualShock4),
            "0ce6" => Some(Self::DualSense),
            "0df2" => Some(Self::Edge),
            _ => None,
        }
    }
}

/// How long the reports of a controller on a cable are. They share their
/// number with the short ones sent over Bluetooth but not their layout.
const CABLE_REPORT: usize = 64;

/// The buttons held in `report`, as `model` sends it; `report_length` is
/// that of its longest. `None` for a report that isn't about buttons.
pub(super) fn buttons(model: Model, report_length: usize, report: &[u8]) -> Option<Buttons> {
    let cable = report_length == CABLE_REPORT;
    // Where the three bytes of buttons and both triggers are, and whether
    // the Edge's own buttons are in it.
    let (at, left, right, full) = match (model, *report.first()?) {
        (Model::DualSense | Model::Edge, 0x01) if cable => (8, 5, 6, true),
        (Model::DualSense | Model::Edge, 0x31) => (9, 6, 7, true),
        (Model::DualShock4, 0x11) => (7, 10, 11, false),
        // A DualShock 4 by cable, and any of them on Bluetooth until a game
        // asks for more.
        (_, 0x01) => (5, 8, 9, false),
        _ => return None,
    };
    let [first, second, third] = *report.get(at..at + 3)?.as_array()?;
    let mut held = 0;
    let mut add = |on: bool, bit: u32| {
        if on {
            held |= bit;
        }
    };
    // The direction pad, clockwise from up; 8 when let go.
    let direction = first & 0x0f;
    add(matches!(direction, 7 | 0 | 1), Buttons::UP);
    add(matches!(direction, 1..=3), Buttons::RIGHT);
    add(matches!(direction, 3..=5), Buttons::DOWN);
    add(matches!(direction, 5..=7), Buttons::LEFT);
    for (byte, mask, bit) in [
        (first, 0x10, Buttons::X),
        (first, 0x20, Buttons::A),
        (first, 0x40, Buttons::B),
        (first, 0x80, Buttons::Y),
        (second, 0x01, Buttons::LB),
        (second, 0x02, Buttons::RB),
        (second, 0x10, Buttons::VIEW),
        (second, 0x20, Buttons::MENU),
        (second, 0x40, Buttons::LS),
        (second, 0x80, Buttons::RS),
        (third, 0x01, Buttons::PS),
        (third, 0x02, Buttons::TOUCHPAD),
    ] {
        add(byte & mask != 0, bit);
    }
    if full && model == Model::Edge {
        for (mask, bit) in [
            (0x10, Buttons::FN_LEFT),
            (0x20, Buttons::FN_RIGHT),
            (0x40, Buttons::PADDLE_LEFT),
            (0x80, Buttons::PADDLE_RIGHT),
        ] {
            add(third & mask != 0, bit);
        }
    }
    // Halfway, as with XInput.
    add(*report.get(left)? >= 128, Buttons::LT);
    add(*report.get(right)? >= 128, Buttons::RT);
    Some(Buttons(held))
}

#[cfg(windows)]
pub(super) mod imp {
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
        CM_Get_Device_Interface_ListW, CR_SUCCESS,
    };
    use windows::Win32::Devices::HumanInterfaceDevice::{
        HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetFeature, HidD_GetHidGuid,
        HidD_GetPreparsedData, HidP_GetCaps, PHIDP_PREPARSED_DATA,
    };
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, GENERIC_READ, HANDLE,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        ReadFile,
    };
    use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows::core::{GUID, HSTRING, PCWSTR};

    use super::{Buttons, CABLE_REPORT, Model, buttons};

    /// How many controllers are read at once.
    pub const PADS: usize = 4;

    /// Reports taken from a controller in one go: more than it sends between
    /// two reads, which Windows keeps up to 32 of.
    const AT_ONCE: usize = 64;

    /// The Edge's report with its calibration, which makes it send full
    /// reports over Bluetooth, and how long it is.
    const CALIBRATION: u8 = 0x05;
    const CALIBRATION_LENGTH: usize = 41;

    /// The controllers connected.
    #[derive(Default)]
    pub struct Pads {
        pads: [Option<Pad>; PADS],
    }

    impl Pads {
        /// Opens controllers connected since the last time. With `full`, an
        /// Edge on Bluetooth is asked to send its own buttons too: it then
        /// sends longer reports until it is turned off, which a few older
        /// games can't read, so only when a shortcut uses those buttons, or
        /// may as one is being recorded.
        pub fn look(&mut self, full: bool) {
            for path in paths() {
                let Some(model) = Model::of_path(&path) else {
                    continue;
                };
                if self.pads.iter().flatten().any(|pad| pad.path == path) {
                    continue;
                }
                if let Some(free) = self.pads.iter_mut().find(|pad| pad.is_none()) {
                    *free = Pad::open(path, model, full);
                }
            }
        }

        /// Gives `seen` what each controller holds, every time that
        /// changed, or nothing for a place without one, until it returns
        /// `true`. Returns whether it did.
        pub fn read(&mut self, mut seen: impl FnMut(usize, Buttons) -> bool) -> bool {
            for (i, place) in self.pads.iter_mut().enumerate() {
                let Some(pad) = place else {
                    if seen(i, Buttons::OFF) {
                        return true;
                    }
                    continue;
                };
                let mut done = false;
                let connected = pad.read(|held| {
                    done = done || seen(i, held);
                });
                if !connected {
                    *place = None;
                }
                if done {
                    return true;
                }
            }
            false
        }
    }

    /// The paths of all HID devices connected.
    fn paths() -> Vec<String> {
        // SAFETY: fills a buffer of the length passed.
        let list = unsafe {
            let hid: GUID = HidD_GetHidGuid();
            let mut length = 0;
            let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
            if CM_Get_Device_Interface_List_SizeW(
                &raw mut length,
                &raw const hid,
                PCWSTR::null(),
                flags,
            ) != CR_SUCCESS
            {
                return Vec::new();
            }
            let mut list = vec![0u16; length as usize];
            // Fails when a device was added in between; the next look finds
            // it.
            if CM_Get_Device_Interface_ListW(&raw const hid, PCWSTR::null(), &mut list, flags)
                != CR_SUCCESS
            {
                return Vec::new();
            }
            list
        };
        list.split(|&c| c == 0)
            .filter(|path| !path.is_empty())
            .map(String::from_utf16_lossy)
            .collect()
    }

    /// A controller opened, always with a read under way.
    struct Pad {
        path: String,
        model: Model,
        handle: HANDLE,
        /// As long as the controller's longest report, as Windows wants.
        /// Written to by Windows while a read is under way, as is
        /// `overlapped`, so both stay where they are on the heap.
        report: Box<[u8]>,
        overlapped: Box<OVERLAPPED>,
        /// Whether a read is under way.
        reading: bool,
        held: Buttons,
    }

    impl Pad {
        /// `None` when it can't be read, such as when a tool that turns it
        /// into an Xbox controller keeps it for itself.
        fn open(path: String, model: Model, full: bool) -> Option<Self> {
            // SAFETY: opens the device for reading, shared with games.
            let handle = unsafe {
                CreateFileW(
                    &HSTRING::from(&path),
                    GENERIC_READ.0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED,
                    None,
                )
            }
            .ok()?;
            let mut pad = Self {
                path,
                model,
                handle,
                report: Box::default(),
                overlapped: Box::default(),
                reading: false,
                held: Buttons::OFF,
            };
            let length = report_length(handle)?;
            pad.report = vec![0; length].into();
            if full && model == Model::Edge && length != CABLE_REPORT {
                let mut calibration = [0u8; CALIBRATION_LENGTH];
                calibration[0] = CALIBRATION;
                // SAFETY: fills a buffer of the length passed.
                unsafe {
                    HidD_GetFeature(
                        handle,
                        calibration.as_mut_ptr().cast(),
                        calibration.len() as u32,
                    );
                }
            }
            pad.start().then_some(pad)
        }

        /// Starts a read; `false` when the controller is gone.
        fn start(&mut self) -> bool {
            *self.overlapped = OVERLAPPED::default();
            // SAFETY: the buffer and the struct live on the heap until the
            // read ended: `drop` waits for it.
            let started = unsafe {
                ReadFile(
                    self.handle,
                    Some(&mut self.report),
                    None,
                    Some(&raw mut *self.overlapped),
                )
            };
            self.reading = match started {
                Ok(()) => true,
                Err(e) => e.code() == ERROR_IO_PENDING.to_hresult(),
            };
            self.reading
        }

        /// Gives `seen` what is held after each report that came, or once
        /// what was held before. `false` when the controller is gone.
        fn read(&mut self, mut seen: impl FnMut(Buttons)) -> bool {
            let mut came = false;
            for _ in 0..AT_ONCE {
                let mut length = 0;
                // SAFETY: asks for the read under way, without waiting.
                let result = unsafe {
                    GetOverlappedResult(
                        self.handle,
                        &raw const *self.overlapped,
                        &raw mut length,
                        false,
                    )
                };
                if let Err(e) = result {
                    if e.code() != ERROR_IO_INCOMPLETE.to_hresult() {
                        self.reading = false;
                        return false;
                    }
                    break;
                }
                self.reading = false;
                let report = self.report.get(..length as usize).unwrap_or_default();
                if let Some(held) = buttons(self.model, self.report.len(), report) {
                    self.held = held;
                    came = true;
                    seen(held);
                }
                if !self.start() {
                    return false;
                }
            }
            if !came {
                seen(self.held);
            }
            true
        }
    }

    impl Drop for Pad {
        fn drop(&mut self) {
            // SAFETY: ends the read under way and waits until Windows no
            // longer writes to the buffer, then closes the device.
            unsafe {
                if self.reading {
                    let _ = CancelIoEx(self.handle, Some(&raw const *self.overlapped));
                    let mut length = 0;
                    let _ = GetOverlappedResult(
                        self.handle,
                        &raw const *self.overlapped,
                        &raw mut length,
                        true,
                    );
                }
                let _ = CloseHandle(self.handle);
            }
        }
    }

    /// The length of the longest report of the game controller `handle`;
    /// `None` for something else, such as a controller's touchpad.
    fn report_length(handle: HANDLE) -> Option<usize> {
        /// The HID usage of a gamepad: "generic desktop", "game pad".
        const GAMEPAD: (u16, u16) = (1, 5);
        let mut data = PHIDP_PREPARSED_DATA::default();
        let mut caps = HIDP_CAPS::default();
        // SAFETY: the data is freed once read.
        let read = unsafe {
            if HidD_GetPreparsedData(handle, &raw mut data) == 0 {
                return None;
            }
            let read = HidP_GetCaps(data, &raw mut caps) == HIDP_STATUS_SUCCESS;
            HidD_FreePreparsedData(data);
            read
        };
        (read && (caps.UsagePage, caps.Usage) == GAMEPAD)
            .then_some(usize::from(caps.InputReportByteLength))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Finding and reading whatever is connected, usually nothing.
        #[test]
        fn looks_for_controllers() {
            let mut pads = Pads::default();
            pads.look(false);
            let mut places = 0;
            assert!(!pads.read(|i, _| {
                places = places.max(i + 1);
                false
            }));
            assert_eq!(places, PADS);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A report `length` long that starts with `number`, with the sticks
    /// centered, the direction pad let go and `bytes` from `at`.
    fn report(number: u8, length: usize, at: usize, bytes: [u8; 3]) -> Vec<u8> {
        let mut report = vec![0; length];
        report[0] = number;
        report[at..at + 3].copy_from_slice(&bytes);
        report
    }

    fn b(text: &str) -> Buttons {
        text.parse().unwrap()
    }

    #[test]
    fn told_by_their_path() {
        let cable = r"\\?\HID#VID_054C&PID_0CE6&MI_03#8&1a2b&0&0000#{4d1e55b2}";
        assert_eq!(Model::of_path(cable), Some(Model::DualSense));
        let edge = r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0002054c_pid&0df2#9&1";
        assert_eq!(Model::of_path(edge), Some(Model::Edge));
        let old = r"\\?\hid#vid_054c&pid_09cc&mi_03#8&1";
        assert_eq!(Model::of_path(old), Some(Model::DualShock4));
        for other in [
            r"\\?\hid#vid_045e&pid_0ce6",
            r"\\?\hid#vid_054c&pid_0268",
            r"\\?\hid#vid_054c&pid_0",
            "",
        ] {
            assert_eq!(Model::of_path(other), None, "{other}");
        }
    }

    #[test]
    fn reads_each_kind_of_report() {
        // Create and R1 with the direction pad let go.
        let held = [0x08, 0x12, 0];
        for (model, number, length, at) in [
            (Model::DualSense, 0x01, 64, 8),
            (Model::DualSense, 0x31, 78, 9),
            (Model::DualSense, 0x01, 78, 5),
            (Model::Edge, 0x01, 64, 8),
            (Model::DualShock4, 0x01, 64, 5),
            (Model::DualShock4, 0x01, 547, 5),
            (Model::DualShock4, 0x11, 547, 7),
        ] {
            let report = report(number, length, at, held);
            assert_eq!(
                buttons(model, length, &report),
                Some(b("View+RB")),
                "{model:?}"
            );
        }
        assert_eq!(buttons(Model::DualSense, 64, &[0x02; 64]), None);
        assert_eq!(buttons(Model::DualSense, 64, &[0x01; 9]), None);
        assert_eq!(buttons(Model::DualSense, 64, &[]), None);
    }

    #[test]
    fn reads_the_edges_own_buttons() {
        let held = report(0x01, 64, 8, [0x08, 0, 0x90]);
        assert_eq!(
            buttons(Model::Edge, 64, &held),
            Some(b("FnLeft+PaddleRight"))
        );
        // Not there on others, nor in short reports, where a counter is.
        assert_eq!(buttons(Model::DualSense, 64, &held), Some(Buttons::OFF));
        let short = report(0x01, 78, 5, [0x08, 0, 0xfc]);
        assert_eq!(buttons(Model::Edge, 78, &short), Some(Buttons::OFF));
    }

    #[test]
    fn reads_directions_and_triggers() {
        for (direction, names) in [(1, "Up+Right"), (3, "Down+Right"), (5, "Down+Left")] {
            let held = report(0x01, 64, 8, [direction, 0, 0]);
            assert_eq!(buttons(Model::DualSense, 64, &held), Some(b(names)));
        }
        let mut held = report(0x01, 64, 8, [0x08, 0x0c, 0]);
        held[5] = 127;
        held[6] = 128;
        assert_eq!(
            buttons(Model::DualSense, 64, &held),
            Some(Buttons(Buttons::RT))
        );
    }
}
