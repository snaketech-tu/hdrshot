//! Region screenshots on Windows. The region shortcut, or the tray menu,
//! captures the screen with the mouse pointer and shows it frozen in a
//! window over it, dimmed. Dragging a box with the left button saves just
//! that part, in HDR like any screenshot; a click without dragging saves
//! the window under the pointer instead. Escape, a right click, switching
//! to another window or a minute without a choice cancels.
//!
//! The overlay is a plain Win32 window drawn with GDI, apart from the
//! app's egui window, so it works the same with the app in the tray. It
//! shows an SDR copy of the HDR picture, as GDI can only draw SDR.

use std::time::Duration;

use rayon::prelude::*;

use crate::screenshot::{Options, Rect, Taken};

/// How far the pointer may move between pressing and releasing the button
/// and still count as a click, in pixels either way.
const CLICK_SLOP: i32 = 4;

/// What the user chose on the overlay, in the overlay's coordinates: 0, 0
/// is the screen's top left pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) enum Pick {
    Cancel,
    /// Clicked without dragging: the window there.
    Point(i32, i32),
    /// Dragged a box.
    Area(Rect),
}

/// The box between where the drag started, `from`, and the pointer, `to`,
/// both pixels included, within a screen `width` by `height`.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn drag_rect(from: (i32, i32), to: (i32, i32), width: i32, height: i32) -> Rect {
    let clamp = |v: i32, max: i32| v.clamp(0, (max - 1).max(0));
    let (x0, x1) = (clamp(from.0, width), clamp(to.0, width));
    let (y0, y1) = (clamp(from.1, height), clamp(to.1, height));
    Rect {
        left: x0.min(x1),
        top: y0.min(y1),
        right: x0.max(x1) + 1,
        bottom: y0.max(y1) + 1,
    }
}

/// What releasing the button at `to` after pressing it at `from` picks.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn pick(from: (i32, i32), to: (i32, i32), width: i32, height: i32) -> Pick {
    let click = (to.0 - from.0).abs() < CLICK_SLOP && (to.1 - from.1).abs() < CLICK_SLOP;
    if click {
        Pick::Point(from.0, from.1)
    } else {
        Pick::Area(drag_rect(from, to, width, height))
    }
}

/// The size label shown with the box, e.g. "1920 x 1080".
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn size_label(rect: Rect) -> String {
    format!("{} x {}", rect.width(), rect.height())
}

/// Where the size label, `label` wide and high, goes for the box
/// `selection` on a screen `width` by `height`: below the box at its left
/// edge, else above it, else inside its top left corner when the box fills
/// the screen; `gap` pixels from the box and always on the screen.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn label_place(
    selection: Rect,
    label: (i32, i32),
    width: i32,
    height: i32,
    gap: i32,
) -> (i32, i32) {
    let (w, h) = label;
    let fit_x = |x: i32| x.min(width - w).max(0);
    let fit_y = |y: i32| y.min(height - h).max(0);
    let below = selection.bottom + gap;
    let above = selection.top - gap - h;
    if below + h <= height {
        (fit_x(selection.left), below)
    } else if above >= 0 {
        (fit_x(selection.left), above)
    } else {
        (fit_x(selection.left + gap), fit_y(selection.top + gap))
    }
}

/// Below this, relative to SDR white, the preview shows a pixel as is;
/// brighter ones are rolled off smoothly into the rest of the range.
const KNEE: f32 = 0.9;

/// Highlight roll-off: `value` relative to SDR white (1.0) to 0..1, the
/// identity up to the knee, then approaching 1 without reaching it.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn roll_off(value: f32) -> f32 {
    if value <= KNEE {
        return value.max(0.0);
    }
    let x = (value - KNEE) / (1.0 - KNEE);
    KNEE + (1.0 - KNEE) * x / (1.0 + x)
}

/// How bright the dimmed part of the overlay is, out of 256.
const DIM: u32 = 110;

/// Fills `bright` with an 8-bit sRGB copy of `pixels` (half floats,
/// scRGB) as GDI takes it (0x00RRGGBB), and `dim` with the same darkened.
/// `white` is the scRGB value of SDR white, which shows as white; brighter
/// pixels are rolled off by their brightest channel, which keeps their hue.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn fill_preview(pixels: &[[u16; 4]], white: f32, bright: &mut [u32], dim: &mut [u32]) {
    // sRGB encoding by table, a hundredfold faster than `powf` per pixel.
    const STEPS: usize = 4096;
    let table: Vec<u8> = (0..STEPS)
        .map(|i| {
            let v = hdrshot_core::color::srgb_encode(i as f32 / (STEPS - 1) as f32);
            (v * 255.0).round() as u8
        })
        .collect();
    let scale = 1.0 / white.max(0.01);
    // Every half float relative to white, by table too; NaN is 0.
    let linear: Vec<f32> = (0..=u16::MAX)
        .map(|h| half::f16::from_bits(h).to_f32().max(0.0) * scale)
        .collect();
    let encode =
        |c: f32| u32::from(table[((c * (STEPS - 1) as f32 + 0.5) as usize).min(STEPS - 1)]);
    let darken = |c: u32| (c * DIM) >> 8;
    const CHUNK: usize = 16 * 1024;
    pixels
        .par_chunks(CHUNK)
        .zip(bright.par_chunks_mut(CHUNK))
        .zip(dim.par_chunks_mut(CHUNK))
        .for_each(|((pixels, bright), dim)| {
            for ((p, b), d) in pixels.iter().zip(bright).zip(dim) {
                let rgb = [p[0], p[1], p[2]].map(|h| linear[usize::from(h)]);
                let peak = rgb[0].max(rgb[1]).max(rgb[2]);
                let factor = if peak > KNEE && peak.is_finite() {
                    roll_off(peak) / peak
                } else if peak.is_finite() {
                    1.0
                } else {
                    0.0
                };
                let [r, g, bl] = rgb.map(|c| encode((c * factor).clamp(0.0, 1.0)));
                *b = (r << 16) | (g << 8) | bl;
                *d = (darken(r) << 16) | (darken(g) << 8) | darken(bl);
            }
        });
}

/// Takes a region screenshot after `delay`, on a thread of its own, and
/// sends the outcome; nothing when the user cancels.
#[cfg_attr(not(windows), allow(unused_variables))]
pub(crate) fn take_later(
    delay: Duration,
    options: Options,
    taken: std::sync::mpsc::Sender<Taken>,
    ctx: egui::Context,
) {
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        #[cfg(windows)]
        let outcome = imp::take(&options);
        #[cfg(not(windows))]
        let outcome = Some(Err("Screenshots need Windows".to_owned()));
        if let Some(outcome) = outcome
            && taken.send(outcome).is_ok()
        {
            ctx.request_repaint();
        }
    });
}

/// The overlay and the region flow.
#[cfg(windows)]
pub(crate) mod imp {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use windows::Win32::Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
        DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
        DISPLAYCONFIG_SDR_WHITE_LEVEL, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
        DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS,
        QueryDisplayConfig,
    };
    use windows::Win32::Foundation::{
        COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
    };
    use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CLEARTYPE_QUALITY,
        CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush,
        DEFAULT_CHARSET, DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint, FW_SEMIBOLD, FillRect,
        FrameRect, GetMonitorInfoW, GetTextExtentPoint32W, HBITMAP, HBRUSH, HDC, HGDIOBJ, HMONITOR,
        InvalidateRect, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MONITORINFOEXW, MonitorFromPoint,
        OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, SelectObject, SetBkMode, SetTextColor,
        TRANSPARENT, TextOutW,
    };
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetThreadDpiAwarenessContext,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
        GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, IDC_CROSS,
        KillTimer, LoadCursorW, MSG, PostQuitMessage, RegisterClassExW, SW_SHOW,
        SetForegroundWindow, SetTimer, ShowWindow, WA_INACTIVE, WM_ACTIVATE, WM_CLOSE,
        WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
        WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WindowFromPoint,
    };
    use windows::core::{BOOL, PCWSTR, w};

    use super::{Pick, drag_rect, fill_preview, label_place, pick, size_label};
    use crate::screenshot::imp::{app_window, capture, game_of, save, window_rect};
    use crate::screenshot::{
        Area, Frame, Options, Rect, Shot, Taken, check_folder, shot_folder, window_area,
    };

    /// The overlay closes by itself after this long without a choice, so
    /// it can never be stuck over the screen.
    const TIMEOUT_MS: u32 = 60_000;
    const TIMER_ID: usize = 1;

    /// SDR white in scRGB when Windows doesn't say: 200 nits, near what
    /// Windows uses by default for SDR content on an HDR screen.
    const DEFAULT_SDR_WHITE: f32 = 2.5;

    /// What the hint at the top of the overlay says before dragging.
    const HINT: &str = "Drag a box to save it in HDR. Click to take a window. Escape cancels.";

    /// Freezes the screen with the pointer, lets the user pick a part of it
    /// and saves that part as the options say. `None` when cancelled.
    pub fn take(options: &Options) -> Option<Taken> {
        if let Err(e) = check_folder(options) {
            return Some(Err(e));
        }
        // SAFETY: initializes COM for this thread, as saving needs; the
        // pointer call only reads.
        let monitor = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut point = POINT::default();
            let _ = GetCursorPos(&mut point);
            MonitorFromPoint(point, MONITOR_DEFAULTTOPRIMARY)
        };
        let frame = match capture(monitor) {
            Ok(frame) => frame,
            Err(e) => return Some(Err(e)),
        };
        let white = if frame.hdr {
            sdr_white(monitor).unwrap_or(DEFAULT_SDR_WHITE)
        } else {
            // Windows composes an SDR screen with white at 1.
            1.0
        };
        let picked = match show(&frame, white) {
            Ok(picked) => picked,
            Err(e) => return Some(Err(e)),
        };
        let (left, top) = (frame.left, frame.top);
        // The overlay is gone by now, so the windows found are the ones it
        // covered.
        let (part, window, area) = match picked {
            Pick::Cancel => return None,
            Pick::Area(rect) => {
                let rect = Rect {
                    left: rect.left + left,
                    top: rect.top + top,
                    right: rect.right + left,
                    bottom: rect.bottom + top,
                };
                let center = POINT {
                    x: rect.left + rect.width() / 2,
                    y: rect.top + rect.height() / 2,
                };
                (Some(rect), window_at(center), Area::Region)
            }
            Pick::Point(x, y) => {
                let window = window_at(POINT {
                    x: x + left,
                    y: y + top,
                });
                let part = window
                    .and_then(window_rect)
                    .and_then(|rect| window_area(rect, frame.bounds()));
                let area = if part.is_some() {
                    Area::Window
                } else {
                    Area::Screen
                };
                (part, window, area)
            }
        };
        let cut = part.and_then(|rect| frame.crop(rect));
        let (frame, area) = match &cut {
            Some(cut) => (cut, area),
            None => (&frame, Area::Screen),
        };
        let game = game_of(window);
        Some(
            save(frame, &shot_folder(options, &game), &game).map(|path| Shot {
                path,
                game,
                hdr: frame.hdr,
                area,
            }),
        )
    }

    /// The app window shown at `point` on the desktop, if any.
    fn window_at(point: POINT) -> Option<HWND> {
        // SAFETY: only reads.
        app_window(unsafe { WindowFromPoint(point) })
    }

    /// SDR white on `monitor` in scRGB, as set with the SDR content
    /// brightness slider in Windows' HDR settings.
    fn sdr_white(monitor: HMONITOR) -> Option<f32> {
        // SAFETY: the structs' sizes are passed with them, and the arrays'
        // lengths with the arrays.
        unsafe {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if !GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()).as_bool() {
                return None;
            }
            let (mut path_count, mut mode_count) = (0u32, 0u32);
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
                .ok()
                .ok()?;
            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
            .ok()
            .ok()?;
            paths.truncate(path_count as usize);
            let name_end = |name: &[u16]| name.iter().position(|&c| c == 0).unwrap_or(name.len());
            let device = &info.szDevice[..name_end(&info.szDevice)];
            for path in &paths {
                let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                    header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                        size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                        adapterId: path.sourceInfo.adapterId,
                        id: path.sourceInfo.id,
                    },
                    ..Default::default()
                };
                if DisplayConfigGetDeviceInfo(&mut source.header) != 0 {
                    continue;
                }
                let name = &source.viewGdiDeviceName;
                if &name[..name_end(name)] != device {
                    continue;
                }
                let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL {
                    header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                        size: size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                        adapterId: path.targetInfo.adapterId,
                        id: path.targetInfo.id,
                    },
                    SDRWhiteLevel: 0,
                };
                if DisplayConfigGetDeviceInfo(&mut white.header) == 0 && white.SDRWhiteLevel > 0 {
                    // In thousandths of 80 nits, which is 1 in scRGB.
                    return Some(white.SDRWhiteLevel as f32 / 1000.0);
                }
            }
            None
        }
    }

    /// A memory DC with a 32-bit top-down bitmap selected into it.
    struct Canvas {
        dc: HDC,
        bitmap: HBITMAP,
        old: HGDIOBJ,
    }

    impl Canvas {
        /// A canvas `width` by `height` and its pixels, 0x00RRGGBB, which
        /// live as long as it does.
        fn new(width: i32, height: i32) -> Option<(Self, *mut u32)> {
            // SAFETY: the bitmap is selected into the DC made here, and
            // both are freed in `drop`.
            unsafe {
                let dc = CreateCompatibleDC(None);
                if dc.is_invalid() {
                    return None;
                }
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: width,
                        // Negative for rows from the top down, as in a frame.
                        biHeight: -height,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits = std::ptr::null_mut();
                let bitmap =
                    match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                        Ok(bitmap) if !bits.is_null() => bitmap,
                        Ok(bitmap) => {
                            let _ = DeleteObject(bitmap.into());
                            let _ = DeleteDC(dc);
                            return None;
                        }
                        Err(_) => {
                            let _ = DeleteDC(dc);
                            return None;
                        }
                    };
                let old = SelectObject(dc, bitmap.into());
                Some((Self { dc, bitmap, old }, bits.cast()))
            }
        }
    }

    impl Drop for Canvas {
        fn drop(&mut self) {
            // SAFETY: frees what `new` made, the bitmap once it's no longer
            // selected.
            unsafe {
                SelectObject(self.dc, self.old);
                let _ = DeleteDC(self.dc);
                let _ = DeleteObject(self.bitmap.into());
            }
        }
    }

    /// A GDI pen, brush or font, deleted with this.
    struct Object(HGDIOBJ);

    impl Drop for Object {
        fn drop(&mut self) {
            // SAFETY: made by this module and no longer selected anywhere:
            // the canvases are dropped first.
            unsafe {
                let _ = DeleteObject(self.0);
            }
        }
    }

    /// The overlay's state. Only used on its thread; the cells let the
    /// window procedure run again while it runs, as Windows calls it from
    /// within some of the calls it makes.
    struct Overlay {
        width: i32,
        height: i32,
        /// The frozen screen as is and dimmed.
        bright: Canvas,
        dim: Canvas,
        /// Where a frame is drawn before it goes to the screen in one go,
        /// so nothing flickers.
        back: Canvas,
        // After the canvases, so dropped once no DC holds them.
        _font: Object,
        border: Object,
        label: Object,
        /// Pixels between the box and its label, and around the label's
        /// text, for the screen's scale.
        gap: i32,
        pad: i32,
        /// Where the drag started, while dragging.
        anchor: Cell<Option<(i32, i32)>>,
        pointer: Cell<(i32, i32)>,
        picked: Cell<Option<Pick>>,
        /// Whether the overlay has had the focus, so losing it cancels.
        active: Cell<bool>,
        /// Whether the focus is watched: not while bringing the overlay to
        /// the front, which can take it away and back.
        watch_focus: Cell<bool>,
    }

    thread_local! {
        static OVERLAY: RefCell<Option<Rc<Overlay>>> = const { RefCell::new(None) };
    }

    fn current() -> Option<Rc<Overlay>> {
        OVERLAY.with(|o| o.borrow().clone())
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn rect(r: Rect) -> RECT {
        RECT {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }

    impl Overlay {
        fn finish(&self, picked: Pick) {
            if self.picked.get().is_none() {
                self.picked.set(Some(picked));
            }
        }

        /// The box being dragged, if any.
        fn selection(&self) -> Option<Rect> {
            let anchor = self.anchor.get()?;
            Some(drag_rect(
                anchor,
                self.pointer.get(),
                self.width,
                self.height,
            ))
        }

        /// The size of `text` in the label font, with its padding.
        fn text_size(&self, text: &[u16]) -> (i32, i32) {
            let mut size = SIZE::default();
            // SAFETY: the font is selected into the back canvas.
            unsafe {
                let _ = GetTextExtentPoint32W(self.back.dc, text, &mut size);
            }
            (size.cx + 2 * self.pad, size.cy + 2 * self.pad)
        }

        /// The size label for `selection` and where it goes.
        fn size_label(&self, selection: Rect) -> (Vec<u16>, Rect) {
            let text = wide(&size_label(selection));
            let (w, h) = self.text_size(&text);
            let (x, y) = label_place(selection, (w, h), self.width, self.height, self.gap);
            let place = Rect {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            (text, place)
        }

        /// The hint at the top and where it goes.
        fn hint(&self) -> (Vec<u16>, Rect) {
            let text = wide(HINT);
            let (w, h) = self.text_size(&text);
            let x = ((self.width - w) / 2).max(0);
            let y = self.gap * 4;
            let place = Rect {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            (text, place)
        }

        /// The parts of the screen the box and its label (or the hint)
        /// cover now, to be drawn again when they change.
        fn drawn(&self) -> [Rect; 2] {
            match self.selection() {
                Some(selection) => [
                    Rect {
                        left: selection.left - 1,
                        top: selection.top - 1,
                        right: selection.right + 1,
                        bottom: selection.bottom + 1,
                    },
                    self.size_label(selection).1,
                ],
                None => {
                    let hint = self.hint().1;
                    [hint, hint]
                }
            }
        }

        fn invalidate(&self, hwnd: HWND, parts: [Rect; 2]) {
            for part in parts {
                // SAFETY: the window is this overlay's.
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), Some(&rect(part)), false);
                }
            }
        }

        /// Draws a label: white text on a dark box.
        fn draw_label(&self, text: &[u16], place: Rect) {
            // SAFETY: draws on the back canvas with objects made here.
            unsafe {
                FillRect(self.back.dc, &rect(place), HBRUSH(self.label.0.0));
                let _ = TextOutW(
                    self.back.dc,
                    place.left + self.pad,
                    place.top + self.pad,
                    text,
                );
            }
        }

        fn paint(&self, hwnd: HWND) {
            // SAFETY: draws within BeginPaint and EndPaint, from canvases
            // the size of the window.
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let clip = ps.rcPaint;
                let (cw, ch) = (clip.right - clip.left, clip.bottom - clip.top);
                let back = self.back.dc;
                let _ = BitBlt(
                    back,
                    clip.left,
                    clip.top,
                    cw,
                    ch,
                    Some(self.dim.dc),
                    clip.left,
                    clip.top,
                    SRCCOPY,
                );
                match self.selection() {
                    Some(selection) => {
                        let _ = BitBlt(
                            back,
                            selection.left,
                            selection.top,
                            selection.width(),
                            selection.height(),
                            Some(self.bright.dc),
                            selection.left,
                            selection.top,
                            SRCCOPY,
                        );
                        let frame = RECT {
                            left: selection.left - 1,
                            top: selection.top - 1,
                            right: selection.right + 1,
                            bottom: selection.bottom + 1,
                        };
                        FrameRect(back, &frame, HBRUSH(self.border.0.0));
                        let (text, place) = self.size_label(selection);
                        self.draw_label(&text, place);
                    }
                    None => {
                        let (text, place) = self.hint();
                        self.draw_label(&text, place);
                    }
                }
                if !hdc.is_invalid() {
                    let _ = BitBlt(
                        hdc,
                        clip.left,
                        clip.top,
                        cw,
                        ch,
                        Some(back),
                        clip.left,
                        clip.top,
                        SRCCOPY,
                    );
                }
                let _ = EndPaint(hwnd, &ps);
            }
        }
    }

    /// The pointer's place in a mouse message, which can be off the window
    /// while the mouse is captured.
    fn mouse_point(lparam: LPARAM) -> (i32, i32) {
        let x = i32::from((lparam.0 & 0xffff) as u16 as i16);
        let y = i32::from(((lparam.0 >> 16) & 0xffff) as u16 as i16);
        (x, y)
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let Some(o) = current() else {
            // SAFETY: the default handling, as for any message.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        };
        // SAFETY: Win32 calls on this overlay's own window.
        unsafe {
            match msg {
                WM_PAINT => o.paint(hwnd),
                // Painting covers all of it.
                WM_ERASEBKGND => return LRESULT(1),
                WM_LBUTTONDOWN => {
                    let before = o.drawn();
                    let point = mouse_point(lparam);
                    o.anchor.set(Some(point));
                    o.pointer.set(point);
                    SetCapture(hwnd);
                    o.invalidate(hwnd, before);
                    o.invalidate(hwnd, o.drawn());
                }
                WM_MOUSEMOVE => {
                    let point = mouse_point(lparam);
                    if o.anchor.get().is_some() && point != o.pointer.get() {
                        let before = o.drawn();
                        o.pointer.set(point);
                        o.invalidate(hwnd, before);
                        o.invalidate(hwnd, o.drawn());
                    } else {
                        o.pointer.set(point);
                    }
                }
                WM_LBUTTONUP => {
                    if let Some(anchor) = o.anchor.get() {
                        o.finish(pick(anchor, mouse_point(lparam), o.width, o.height));
                    }
                    let _ = ReleaseCapture();
                }
                // On release, so that the release doesn't reach the window
                // below, e.g. opening a menu in it.
                WM_RBUTTONDOWN => {}
                WM_RBUTTONUP => o.finish(Pick::Cancel),
                WM_KEYDOWN if wparam.0 == usize::from(VK_ESCAPE.0) => o.finish(Pick::Cancel),
                WM_ACTIVATE => {
                    if o.watch_focus.get() {
                        if (wparam.0 & 0xffff) as u32 == WA_INACTIVE {
                            if o.active.get() {
                                o.finish(Pick::Cancel);
                            }
                        } else {
                            o.active.set(true);
                        }
                    }
                    // Which gives the overlay the keyboard focus.
                    return DefWindowProcW(hwnd, msg, wparam, lparam);
                }
                // The picture no longer matches the screen.
                WM_DISPLAYCHANGE | WM_TIMER | WM_CLOSE => o.finish(Pick::Cancel),
                // Stays where it is, covering its screen pixel for pixel.
                WM_DPICHANGED => {}
                _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
        LRESULT(0)
    }

    /// Shows `frame` over its screen and waits for the user's choice.
    fn show(frame: &Frame, white: f32) -> Result<Pick, String> {
        let failed = || "Couldn't show the screen to choose a region on".to_owned();
        let (width, height) = (frame.width as i32, frame.height as i32);
        let count = frame.width * frame.height;
        let (bright, bright_bits) = Canvas::new(width, height).ok_or_else(failed)?;
        let (dim, dim_bits) = Canvas::new(width, height).ok_or_else(failed)?;
        let (back, _) = Canvas::new(width, height).ok_or_else(failed)?;
        // SAFETY: each canvas holds `count` pixels, alive as long as it
        // is, and GDI doesn't touch them until after this.
        unsafe {
            let bright = std::slice::from_raw_parts_mut(bright_bits, count);
            let dim = std::slice::from_raw_parts_mut(dim_bits, count);
            fill_preview(&frame.pixels, white, bright, dim);
        }
        // SAFETY: plain Win32 calls; the window and everything made for it
        // are destroyed before returning.
        unsafe {
            // In case the process isn't aware of each screen's scale, so
            // that the window covers the screen pixel for pixel.
            let dpi_before =
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let picked = run(frame, width, height, bright, dim, back);
            if !dpi_before.is_invalid() {
                SetThreadDpiAwarenessContext(dpi_before);
            }
            picked.ok_or_else(failed)
        }
    }

    /// Makes the overlay window and runs it until the user chooses.
    unsafe fn run(
        frame: &Frame,
        width: i32,
        height: i32,
        bright: Canvas,
        dim: Canvas,
        back: Canvas,
    ) -> Option<Pick> {
        // SAFETY: see `show`.
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(PCWSTR::null()).ok()?.0);
            let class = w!("hdrshot region");
            let class_info = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
                lpszClassName: class,
                ..Default::default()
            };
            // Fails harmlessly when the class exists from an earlier time.
            RegisterClassExW(&class_info);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class,
                w!("hdrshot region"),
                WS_POPUP,
                frame.left,
                frame.top,
                width,
                height,
                None,
                None,
                Some(instance),
                None,
            )
            .ok()?;
            // Shown and gone at once, without fading, as a frozen screen.
            let off = BOOL::from(true);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                (&raw const off).cast(),
                size_of::<BOOL>() as u32,
            );
            let dpi = match GetDpiForWindow(hwnd) {
                0 => 96,
                dpi => dpi as i32,
            };
            let scaled = |v: i32| v * dpi / 96;
            // 9 points.
            let font = CreateFontW(
                -scaled(12),
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            );
            SelectObject(back.dc, font.into());
            SetBkMode(back.dc, TRANSPARENT);
            SetTextColor(back.dc, COLORREF(0x00ff_ffff));
            let overlay = Rc::new(Overlay {
                width,
                height,
                bright,
                dim,
                back,
                _font: Object(font.into()),
                border: Object(CreateSolidBrush(COLORREF(0x00ff_ffff)).into()),
                label: Object(CreateSolidBrush(COLORREF(0x0020_2020)).into()),
                gap: scaled(6),
                pad: scaled(4),
                anchor: Cell::new(None),
                pointer: Cell::new((0, 0)),
                picked: Cell::new(None),
                active: Cell::new(false),
                watch_focus: Cell::new(false),
            });
            OVERLAY.with(|o| *o.borrow_mut() = Some(overlay.clone()));
            SetTimer(Some(hwnd), TIMER_ID, TIMEOUT_MS, None);
            let _ = ShowWindow(hwnd, SW_SHOW);
            bring_to_front(hwnd);
            overlay.active.set(GetForegroundWindow() == hwnd);
            overlay.watch_focus.set(true);
            // Until the user chooses. Other messages for the thread, such
            // as the shortcut pressed again, are dropped.
            let mut quit = None;
            let mut msg = MSG::default();
            while overlay.picked.get().is_none() {
                match GetMessageW(&mut msg, None, 0, 0).0 {
                    0 => {
                        quit = Some(msg.wParam.0 as i32);
                        break;
                    }
                    -1 => break,
                    _ => {
                        DispatchMessageW(&msg);
                    }
                }
            }
            let _ = KillTimer(Some(hwnd), TIMER_ID);
            let _ = ReleaseCapture();
            let _ = DestroyWindow(hwnd);
            OVERLAY.with(|o| *o.borrow_mut() = None);
            // The thread is asked to end: the loop it runs ends too.
            if let Some(code) = quit {
                PostQuitMessage(code);
            }
            Some(overlay.picked.get().unwrap_or(Pick::Cancel))
        }
    }

    /// Makes the overlay the window in front with the keyboard focus, for
    /// Escape. Windows allows it after a hotkey or a choice in the tray
    /// menu, input the app got; if it refuses anyway, joining the input of
    /// the window in front usually works.
    unsafe fn bring_to_front(hwnd: HWND) {
        // SAFETY: plain Win32 calls; the input is detached again.
        unsafe {
            if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
                return;
            }
            let front = GetForegroundWindow();
            let front_thread = GetWindowThreadProcessId(front, None);
            let own = GetCurrentThreadId();
            let attached = front_thread != 0
                && front_thread != own
                && AttachThreadInput(own, front_thread, true).as_bool();
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
            if attached {
                let _ = AttachThreadInput(own, front_thread, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn boxes_from_drags() {
        // Either way round, both ends included.
        assert_eq!(
            drag_rect((10, 20), (30, 25), 100, 100),
            rect(10, 20, 31, 26)
        );
        assert_eq!(
            drag_rect((30, 25), (10, 20), 100, 100),
            rect(10, 20, 31, 26)
        );
        assert_eq!(
            drag_rect((30, 20), (10, 25), 100, 100),
            rect(10, 20, 31, 26)
        );
        // Off the screen, as while the mouse is captured: cut to it.
        assert_eq!(
            drag_rect((50, 50), (-20, 300), 100, 80),
            rect(0, 50, 51, 80)
        );
        assert_eq!(
            drag_rect((-5, -5), (500, 500), 100, 80),
            rect(0, 0, 100, 80)
        );
    }

    #[test]
    fn clicks_and_drags() {
        assert_eq!(pick((10, 10), (12, 13), 100, 100), Pick::Point(10, 10));
        assert_eq!(
            pick((10, 10), (14, 10), 100, 100),
            Pick::Area(rect(10, 10, 15, 11))
        );
        assert_eq!(
            pick((40, 40), (10, 41), 100, 100),
            Pick::Area(rect(10, 40, 41, 42))
        );
    }

    #[test]
    fn labels() {
        assert_eq!(size_label(rect(-10, 0, 1910, 1080)), "1920 x 1080");
        let (w, h) = (1920, 1080);
        let label = (100, 20);
        // Below the box.
        assert_eq!(
            label_place(rect(100, 100, 500, 400), label, w, h, 6),
            (100, 406)
        );
        // At the bottom: above it.
        assert_eq!(
            label_place(rect(100, 500, 500, 1070), label, w, h, 6),
            (100, 474)
        );
        // Kept on the screen at the right.
        assert_eq!(
            label_place(rect(1850, 100, 1900, 200), label, w, h, 6),
            (1820, 206)
        );
        // The whole screen: inside, at the top left.
        assert_eq!(label_place(rect(0, 0, w, h), label, w, h, 6), (6, 6));
    }

    /// Half floats for a few exact values.
    fn half(v: f32) -> u16 {
        half::f16::from_f32(v).to_bits()
    }

    fn preview(pixels: &[[f32; 3]], white: f32) -> (Vec<u32>, Vec<u32>) {
        let pixels: Vec<_> = pixels
            .iter()
            .map(|p| [half(p[0]), half(p[1]), half(p[2]), half(1.0)])
            .collect();
        let mut bright = vec![0; pixels.len()];
        let mut dim = vec![0; pixels.len()];
        fill_preview(&pixels, white, &mut bright, &mut dim);
        (bright, dim)
    }

    #[test]
    fn previews_in_sdr() {
        let (bright, dim) = preview(
            &[
                [0.0, 0.0, 0.0],
                // SDR white on an HDR screen.
                [2.5, 2.5, 2.5],
                // A highlight four times as bright, red.
                [10.0, 0.0, 0.0],
                [-1.0, f32::NAN, f32::INFINITY],
                // 18% gray.
                [0.45, 0.45, 0.45],
            ],
            2.5,
        );
        assert_eq!(bright[0], 0);
        // White is nearly white, a highlight brighter still and as red.
        let white = bright[1] & 0xff;
        assert!((240..255).contains(&white), "{white}");
        assert_eq!(bright[1], white * 0x010101);
        assert!(
            bright[2] >> 16 > white && bright[2] & 0xffff == 0,
            "{:x}",
            bright[2]
        );
        assert_eq!(bright[3], 0);
        // Midtones as they are: 18% is 118 in sRGB.
        assert_eq!(bright[4] & 0xff, 118);
        assert_eq!(dim[4] & 0xff, (118 * DIM) >> 8);
        assert_eq!(dim[1] >> 16, (white * DIM) >> 8);
    }

    #[test]
    fn rolls_off_highlights() {
        assert_eq!(roll_off(0.5), 0.5);
        assert_eq!(roll_off(KNEE), KNEE);
        assert_eq!(roll_off(-1.0), 0.0);
        let mut last = KNEE;
        for v in [1.0, 2.0, 4.0, 16.0, 1000.0] {
            let out = roll_off(v);
            assert!(out > last && out < 1.0, "{v} -> {out}");
            last = out;
        }
        // Smooth at the knee.
        assert!((roll_off(KNEE + 1e-3) - (KNEE + 1e-3)).abs() < 1e-5);
    }
}
