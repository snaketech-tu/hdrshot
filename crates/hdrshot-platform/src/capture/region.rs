//! Region screenshots on Windows. The region shortcut, or the tray menu,
//! captures the screen with the mouse pointer and shows it frozen in a
//! window over it, dimmed. Dragging a box with the left button saves just
//! that part, in HDR like any screenshot; a click without dragging saves
//! the window under the pointer instead. Escape, a right click, switching
//! to another window or a minute without a choice cancels.
//!
//! With [`Options::live_region`] the screen isn't frozen: the overlay only
//! dims it, and the screenshot is taken once the region is picked and the
//! overlay gone.
//!
//! The overlay is a plain Win32 window drawn with GDI, apart from the
//! app's window, so it works the same with the app in the tray and from
//! the command line. Frozen, it
//! shows an SDR copy of the HDR picture, as GDI can only draw SDR.

use std::sync::atomic::{AtomicBool, Ordering};

use rayon::prelude::*;

use crate::capture::{Options, Rect, Taken};

/// How wide and high a dragged box must be at least to count as one, in
/// pixels at 100% scale; a thinner drag is a click.
pub const MIN_DRAG: i32 = 8;

/// Whether a region is being taken: the screen captured and the overlay
/// shown over it, or about to be.
static SHOWING: AtomicBool = AtomicBool::new(false);

/// Whether the overlay shows, or is about to. Other screenshots wait for
/// it, as they would capture it, dimmed.
pub fn showing() -> bool {
    SHOWING.load(Ordering::Acquire)
}

/// Marks the overlay as showing while this lives; `None` if it already
/// is, from the shortcut or the tray menu.
#[cfg_attr(not(windows), allow(dead_code, reason = "only used on Windows"))]
struct Showing;

#[cfg_attr(not(windows), allow(dead_code, reason = "only used on Windows"))]
impl Showing {
    fn begin() -> Option<Self> {
        SHOWING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self)
    }
}

impl Drop for Showing {
    fn drop(&mut self) {
        SHOWING.store(false, Ordering::Release);
    }
}

/// What the user chose on the overlay, in the overlay's coordinates: 0, 0
/// is the screen's top left pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Cancel,
    /// Clicked without dragging: the window there.
    Point(i32, i32),
    /// Dragged a box.
    Area(Rect),
}

/// The box between where the drag started, `from`, and the pointer, `to`,
/// both pixels included, within a screen `width` by `height`.
pub fn drag_rect(from: (i32, i32), to: (i32, i32), width: i32, height: i32) -> Rect {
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

/// What releasing the button at `to` after pressing it at `from` picks: a
/// box at least `min` pixels wide and high, else a click where it was
/// pressed, so that a thin sliver isn't saved by a shaky click.
pub fn pick(from: (i32, i32), to: (i32, i32), width: i32, height: i32, min: i32) -> Pick {
    let rect = drag_rect(from, to, width, height);
    if rect.width() >= min && rect.height() >= min {
        Pick::Area(rect)
    } else {
        Pick::Point(from.0, from.1)
    }
}

/// The first of `windows`, listed from the front with their places, that
/// holds the desktop point `(x, y)`.
pub fn window_at<T: Copy>(windows: &[(T, Rect)], (x, y): (i32, i32)) -> Option<(T, Rect)> {
    windows
        .iter()
        .find(|(_, r)| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y))
        .copied()
}

/// The size label shown with the box, e.g. "1920 x 1080".
pub fn size_label(rect: Rect) -> String {
    format!("{} x {}", rect.width(), rect.height())
}

/// Where the size label, `label` wide and high, goes for the box
/// `selection` on a screen `width` by `height`: below the box at its left
/// edge, else above it, else inside its top left corner when the box fills
/// the screen; `gap` pixels from the box and always on the screen.
pub fn label_place(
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
pub fn roll_off(value: f32) -> f32 {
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
pub fn fill_preview(pixels: &[[u16; 4]], white: f32, bright: &mut [u32], dim: &mut [u32]) {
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

/// Shows the screen with the mouse pointer, frozen or live as `options`
/// say, lets the user pick a part of it and saves that part as they say.
/// `None` when the user cancels.
pub fn take(options: &Options) -> Option<Taken> {
    let taken = take_now(options);
    match &taken {
        Some(taken) => super::history::add("region", taken),
        None => super::history::cancelled(),
    }
    taken
}

#[cfg_attr(
    not(windows),
    allow(clippy::unnecessary_wraps, reason = "None is Windows-only")
)]
fn take_now(options: &Options) -> Option<Taken> {
    if let Err(e) = super::check_folder(options) {
        return Some(Err(e));
    }
    std::thread::sleep(options.delay);
    #[cfg(windows)]
    return imp::take(options);
    #[cfg(not(windows))]
    {
        let _ = options;
        Some(Err(super::NOT_SUPPORTED.to_owned()))
    }
}

/// The overlay and the region flow.
#[cfg(windows)]
pub mod imp {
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
    use windows::Win32::Graphics::Dwm::{
        DWMWA_TRANSITIONS_FORCEDISABLED, DwmFlush, DwmSetWindowAttribute,
    };
    use windows::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BeginPaint,
        BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection,
        CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DIB_RGB_COLORS, DeleteDC, DeleteObject,
        EndPaint, FW_SEMIBOLD, FillRect, FrameRect, GdiFlush, GetMonitorInfoW,
        GetTextExtentPoint32W, HBITMAP, HBRUSH, HDC, HGDIOBJ, HMONITOR, InvalidateRect,
        MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MONITORINFOEXW, MonitorFromPoint,
        OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, SelectObject, SetBkMode, SetTextColor,
        TRANSPARENT, TextOutW, UpdateWindow,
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
        EnumWindows, GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowLongW,
        GetWindowThreadProcessId, IDC_CROSS, IsWindow, KillTimer, LoadCursorW, MSG,
        PostQuitMessage, RegisterClassExW, SW_SHOW, SetForegroundWindow, SetTimer, ShowWindow,
        ULW_ALPHA, UPDATELAYEREDWINDOWINFO, UpdateLayeredWindowIndirect, WA_INACTIVE, WM_ACTIVATE,
        WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN,
        WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
        WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
        WS_POPUP,
    };
    use windows::core::{BOOL, PCWSTR, w};

    use super::{Pick, Showing, drag_rect, fill_preview, label_place, pick, size_label, window_at};
    use crate::capture::imp::{app_window, capture_screens, game_of, save, screens, window_rect};
    use crate::capture::{
        Area, Frame, Options, Rect, Screen, Taken, check_folder, stitch, union, window_area,
    };
    use hdrshot_core::color::SCRGB_WHITE_NITS;

    /// A screen in the overlay.
    struct Part {
        /// Where it is on the desktop.
        bounds: Rect,
        /// Its preview as is and dimmed (see `fill_preview`), until copied
        /// to the overlay.
        bright: Vec<u32>,
        dim: Vec<u32>,
    }

    /// The overlay closes by itself after this long without a choice, so
    /// it can never be stuck over the screen.
    const TIMEOUT_MS: u32 = 60_000;
    const TIMER_ID: usize = 1;

    /// SDR white in scRGB when Windows doesn't say: 200 nits, near what
    /// Windows uses by default for SDR content on an HDR screen.
    const DEFAULT_SDR_WHITE: f32 = 2.5;

    /// What the hint at the top of the overlay says before dragging.
    const HINT: &str = "Drag a box to save it in HDR. Click to take a window. Escape cancels.";
    /// The same when the screenshot is only copied.
    const HINT_COPY: &str = "Drag a box to copy it. Click to copy a window. Escape cancels.";

    /// The screens as [`capture_screens`] gives them.
    type Captured = Result<Vec<(Frame, HMONITOR)>, String>;

    /// The screens the overlay covers.
    struct Screens {
        /// All of them, on the desktop.
        bounds: Rect,
        monitors: Vec<HMONITOR>,
        /// Where each of `monitors` is on the desktop.
        layout: Vec<Rect>,
        /// Where the hint goes: the screen with the pointer, in the
        /// overlay's coordinates.
        hint_area: Rect,
    }

    impl Screens {
        fn new(
            bounds: Rect,
            monitors: Vec<HMONITOR>,
            layout: Vec<Rect>,
            pointer: HMONITOR,
        ) -> Self {
            let on = monitors.iter().position(|&m| m == pointer).unwrap_or(0);
            let screen = layout.get(on).copied().unwrap_or(bounds);
            let hint_area = Rect {
                left: screen.left - bounds.left,
                top: screen.top - bounds.top,
                right: screen.right - bounds.left,
                bottom: screen.bottom - bounds.top,
            };
            Self {
                bounds,
                monitors,
                layout,
                hint_area,
            }
        }
    }

    /// Shows the screens, lets the user pick a part of them and saves that part as the options say. `None` when cancelled.
    pub fn take(options: &Options) -> Option<Taken> {
        if let Err(e) = check_folder(options) {
            return Some(Err(e));
        }
        crate::capture::imp::dpi_aware();
        // Once at a time; other screenshots wait meanwhile.
        let showing = Showing::begin()?;
        // SAFETY: initializes COM for this thread, as saving needs; the
        // pointer call only reads.
        let pointer = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut point = POINT::default();
            let _ = GetCursorPos(&raw mut point);
            MonitorFromPoint(point, MONITOR_DEFAULTTOPRIMARY)
        };
        let hint = if options.clipboard_only {
            HINT_COPY
        } else {
            HINT
        };
        // The window in front as it is now: a game in exclusive full screen
        // can minimize once the overlay shows.
        // SAFETY: only reads.
        let front = unsafe { GetForegroundWindow() };
        let front_game = app_window(front).map(|window| (window, game_of(Some(window))));
        let picked = if options.live_region {
            pick_live(pointer, front, hint)
        } else {
            pick_frozen(pointer, front, hint)
        };
        drop(showing);
        let picked = match picked {
            Ok(picked) => picked?,
            Err(e) => return Some(Err(e)),
        };
        let (part, window, area) =
            picked_area(picked.pick, &picked.frame, &picked.windows, &picked.screens)?;
        let frame = picked.frame;
        let (mut frame, area) = match part.and_then(|rect| frame.crop(rect)) {
            Some(cut) => (cut, area),
            None => (frame, Area::Screen),
        };
        frame.match_screens(&picked.screens);
        let game = match front_game {
            Some((front, game)) if window == Some(front) => game,
            _ => game_of(window),
        };
        Some(save(frame, options, game, area))
    }

    /// What the user picked and the screens to cut it from.
    struct Picked {
        pick: Pick,
        /// All screens in one.
        frame: Frame,
        screens: Vec<Screen>,
        /// The windows in `frame`, from the front.
        windows: Vec<(HWND, Rect)>,
    }

    /// Captures the screens and lets the user pick a part of that frozen
    /// picture. `None` when cancelled.
    fn pick_frozen(
        pointer: HMONITOR,
        front: HWND,
        hint: &'static str,
    ) -> Result<Option<Picked>, String> {
        // Every screen, so that a box can reach across them.
        let (frames, monitors): (Vec<Frame>, Vec<HMONITOR>) =
            capture_screens()?.into_iter().unzip();
        let parts: Vec<Part> = frames.iter().map(preview_part).collect();
        let screens: Vec<Screen> = frames.iter().map(Frame::screen).collect();
        let frame = stitch(frames).ok_or("No screen found")?;
        // As they show now, before the overlay covers them.
        let windows = shown_windows();
        let layout = parts.iter().map(|part| part.bounds).collect();
        let over = Screens::new(frame.bounds(), monitors, layout, pointer);
        let (pick, _) = show(over, Some(parts), front, hint)?;
        Ok((pick != Pick::Cancel).then_some(Picked {
            pick,
            frame,
            screens,
            windows,
        }))
    }

    /// Lets the user pick a part of the screens as they go on, then
    /// captures them. `None` when cancelled.
    fn pick_live(
        pointer: HMONITOR,
        front: HWND,
        hint: &'static str,
    ) -> Result<Option<Picked>, String> {
        let monitors = screens().map_err(|e| e.message())?;
        let (monitors, layout): (Vec<HMONITOR>, Vec<Rect>) = monitors
            .into_iter()
            .filter_map(|monitor| Some((monitor, monitor_rect(monitor)?)))
            .unzip();
        let bounds = union(layout.iter().copied()).ok_or("No screen found")?;
        let over = Screens::new(bounds, monitors, layout, pointer);
        let (pick, captured) = show(over, None, front, hint)?;
        let Some(captured) = captured else {
            return Ok(None);
        };
        let windows = shown_windows();
        let frames: Vec<Frame> = captured?.into_iter().map(|(f, _)| f).collect();
        let screens: Vec<Screen> = frames.iter().map(Frame::screen).collect();
        let frame = stitch(frames).ok_or("No screen found")?;
        if frame.bounds() != bounds {
            return Err("The screens changed while a region was being chosen".to_owned());
        }
        Ok(Some(Picked {
            pick,
            frame,
            screens,
            windows,
        }))
    }

    /// One screen's overlay: its picture bright and dimmed.
    fn preview_part(frame: &Frame) -> Part {
        let white = if frame.hdr {
            frame
                .sdr_white
                .map_or(DEFAULT_SDR_WHITE, |nits| nits / SCRGB_WHITE_NITS)
        } else {
            // Windows composes an SDR screen with white at 1.
            1.0
        };
        let count = frame.pixels.len();
        let (mut bright, mut dim) = (vec![0; count], vec![0; count]);
        fill_preview(&frame.pixels, white, &mut bright, &mut dim);
        Part {
            bounds: frame.bounds(),
            bright,
            dim,
        }
    }

    /// The part of the desktop `picked` stands for, the window there and
    /// what kind of shot it is; `None` when cancelled.
    fn picked_area(
        picked: Pick,
        frame: &Frame,
        windows: &[(HWND, Rect)],
        screens: &[Screen],
    ) -> Option<(Option<Rect>, Option<HWND>, Area)> {
        let (left, top) = (frame.left, frame.top);
        match picked {
            Pick::Cancel => None,
            Pick::Area(rect) => {
                let rect = Rect {
                    left: rect.left + left,
                    top: rect.top + top,
                    right: rect.right + left,
                    bottom: rect.bottom + top,
                };
                let center = (rect.left + rect.width() / 2, rect.top + rect.height() / 2);
                let window = window_at(windows, center).map(|(window, _)| window);
                Some((Some(rect), window, Area::Region))
            }
            Pick::Point(x, y) => {
                let point = (x + left, y + top);
                let found = window_at(windows, point);
                let window = found.map(|(window, _)| window);
                // The screen clicked on, which is taken when the window
                // fills it or no window is there.
                let screen = screens
                    .iter()
                    .map(|s| s.bounds)
                    .find(|r| window_at(&[((), *r)], point).is_some())
                    .unwrap_or_else(|| frame.bounds());
                match found.and_then(|(_, rect)| window_area(rect, screen)) {
                    Some(rect) => Some((Some(rect), window, Area::Window)),
                    None => Some((Some(screen), window, Area::Screen)),
                }
            }
        }
    }

    /// The app windows that show on the desktop and where, from the front
    /// back, leaving out those the pointer clicks through, such as a
    /// game's overlay.
    fn shown_windows() -> Vec<(HWND, Rect)> {
        unsafe extern "system" fn add(window: HWND, list: LPARAM) -> BOOL {
            // SAFETY: `list` is the vector below, borrowed for the call.
            let list = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
            list.push(window);
            BOOL::from(true)
        }
        let mut all: Vec<HWND> = Vec::new();
        // SAFETY: the callback only pushes to `all`, which outlives the
        // call; EnumWindows lists top-level windows from the front back.
        unsafe {
            let _ = EnumWindows(Some(add), LPARAM((&raw mut all) as isize));
        }
        all.into_iter()
            .filter(|&window| app_window(window) == Some(window))
            .filter(|&window| {
                // SAFETY: only reads.
                let style = unsafe { GetWindowLongW(window, GWL_EXSTYLE) } as u32;
                let through = WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;
                style & through != through
            })
            .filter_map(|window| Some((window, window_rect(window)?)))
            .collect()
    }

    /// Where `monitor` is on the desktop now, if it still is.
    fn monitor_rect(monitor: HMONITOR) -> Option<Rect> {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: the struct's size is passed with it.
        if !unsafe { GetMonitorInfoW(monitor, &raw mut info) }.as_bool() {
            return None;
        }
        let r = info.rcMonitor;
        Some(Rect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        })
    }

    /// SDR white on `monitor` in scRGB, as set with the SDR content
    /// brightness slider in Windows' HDR settings.
    pub(crate) fn sdr_white(monitor: HMONITOR) -> Option<f32> {
        // SAFETY: the structs' sizes are passed with them, and the arrays'
        // lengths with the arrays.
        unsafe {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if !GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()).as_bool() {
                return None;
            }
            let (mut path_count, mut mode_count) = (0u32, 0u32);
            GetDisplayConfigBufferSizes(
                QDC_ONLY_ACTIVE_PATHS,
                &raw mut path_count,
                &raw mut mode_count,
            )
            .ok()
            .ok()?;
            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &raw mut path_count,
                paths.as_mut_ptr(),
                &raw mut mode_count,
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
                if DisplayConfigGetDeviceInfo(&raw mut source.header) != 0 {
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
                if DisplayConfigGetDeviceInfo(&raw mut white.header) == 0 && white.SDRWhiteLevel > 0
                {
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
        /// The DC's own font, once another is selected into it.
        old_font: Option<HGDIOBJ>,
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
                let bitmap = match CreateDIBSection(
                    Some(dc),
                    &raw const info,
                    DIB_RGB_COLORS,
                    &raw mut bits,
                    None,
                    0,
                ) {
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
                Some((
                    Self {
                        dc,
                        bitmap,
                        old,
                        old_font: None,
                    },
                    bits.cast(),
                ))
            }
        }

        /// Draws text in `font` from now on, which must outlive the canvas.
        fn select_font(&mut self, font: HGDIOBJ) {
            // SAFETY: the DC is this canvas's; its own font is put back in
            // `drop`, so the DC never goes with `font` selected.
            let old = unsafe { SelectObject(self.dc, font) };
            self.old_font.get_or_insert(old);
        }
    }

    impl Drop for Canvas {
        fn drop(&mut self) {
            // SAFETY: frees what `new` made, the bitmap once it's no longer
            // selected.
            unsafe {
                if let Some(font) = self.old_font {
                    SelectObject(self.dc, font);
                }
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

    /// What the overlay shows behind the box and the labels.
    enum Behind {
        /// The frozen screen as is and dimmed.
        Frozen { bright: Canvas, dim: Canvas },
        /// The screen as it goes on, darkened. Holds the pixels of the
        /// overlay's back canvas, whose top 8 bits say how much each covers
        /// what is below: Windows puts the two together.
        Live { pixels: *mut u32 },
    }

    /// Black that dims what is below as much as a frozen screen is.
    const LIVE_DIM: u32 = (255 - super::DIM) << 24;
    /// Nearly nothing, for the box: clicks go through a pixel that covers
    /// nothing at all.
    const LIVE_BRIGHT: u32 = 1 << 24;
    const OPAQUE: u32 = 0xff << 24;

    /// The overlay's state. Only used on its thread; the cells let the
    /// window procedure run again while it runs, as Windows calls it from
    /// within some of the calls it makes.
    struct Overlay {
        width: i32,
        height: i32,
        /// What is behind the box and the labels.
        behind: Behind,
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
        /// The least width and height of a box, for the screen's scale.
        min_drag: i32,
        screens: Screens,
        hint: &'static str,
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
                let _ = GetTextExtentPoint32W(self.back.dc, text, &raw mut size);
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
            let text = wide(self.hint);
            let (w, h) = self.text_size(&text);
            let area = self.screens.hint_area;
            let x = (area.left + (area.width() - w) / 2).max(area.left);
            let y = area.top + self.gap * 4;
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
            if let Some(selection) = self.selection() {
                [Self::outline(selection), self.size_label(selection).1]
            } else {
                let hint = self.hint().1;
                [hint, hint]
            }
        }

        /// Repaints what was drawn `before` and what is drawn now.
        fn redraw(&self, hwnd: HWND, before: [Rect; 2]) {
            if let Behind::Live { pixels } = self.behind {
                if let Some(all) = union(before.into_iter().chain(self.drawn())) {
                    self.paint_live(hwnd, pixels, all);
                }
                return;
            }
            for part in before.into_iter().chain(self.drawn()) {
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

        /// The whole overlay, in its own coordinates.
        fn all(&self) -> Rect {
            Rect {
                left: 0,
                top: 0,
                right: self.width,
                bottom: self.height,
            }
        }

        /// The outline of the box `selection`: a pixel around it.
        fn outline(selection: Rect) -> Rect {
            Rect {
                left: selection.left - 1,
                top: selection.top - 1,
                right: selection.right + 1,
                bottom: selection.bottom + 1,
            }
        }

        /// Draws the part `dirty` of a live overlay and shows it. `pixels`
        /// are the back canvas's.
        fn paint_live(&self, hwnd: HWND, pixels: *mut u32, dirty: Rect) {
            let Some(dirty) = dirty.intersect(self.all()) else {
                return;
            };
            let change = |area: Rect, to: &dyn Fn(&mut [u32])| {
                let Some(area) = area.intersect(dirty) else {
                    return;
                };
                for y in area.top..area.bottom {
                    let start = y as usize * self.width as usize + area.left as usize;
                    // SAFETY: within the canvas, as `dirty` is, which lives
                    // as long as the overlay; GDI is flushed first.
                    to(unsafe {
                        std::slice::from_raw_parts_mut(pixels.add(start), area.width() as usize)
                    });
                }
            };
            // GDI leaves the top bits 0, which would be nothing at all.
            let cover = |row: &mut [u32]| row.iter_mut().for_each(|p| *p |= OPAQUE);
            // SAFETY: draws on the back canvas with objects made here.
            unsafe {
                let _ = GdiFlush();
                change(dirty, &|row| row.fill(LIVE_DIM));
                let (text, place) = if let Some(selection) = self.selection() {
                    change(Self::outline(selection), &|row| {
                        row.fill(OPAQUE | 0x00ff_ffff);
                    });
                    change(selection, &|row| row.fill(LIVE_BRIGHT));
                    self.size_label(selection)
                } else {
                    self.hint()
                };
                self.draw_label(&text, place);
                let _ = GdiFlush();
                change(place, &cover);
            }
            self.present(hwnd, dirty);
        }

        /// Makes a live overlay fully see-through and waits until the screen
        /// shows it so. `pixels` are the back canvas's.
        fn vanish(&self, hwnd: HWND, pixels: *mut u32) {
            let count = self.width as usize * self.height as usize;
            // SAFETY: the canvas holds that many pixels and lives as long as
            // the overlay; GDI is flushed first. The rest only waits.
            unsafe {
                let _ = GdiFlush();
                std::slice::from_raw_parts_mut(pixels, count).fill(0);
                self.present(hwnd, self.all());
                // The first may end with a frame already under way.
                let _ = DwmFlush();
                let _ = DwmFlush();
            }
        }

        /// Shows the part `dirty` of the back canvas on a live overlay.
        fn present(&self, hwnd: HWND, dirty: Rect) {
            // SAFETY: passes the canvas, as large as the window, with plain
            // structs that live for the call.
            unsafe {
                let at = POINT {
                    x: self.screens.bounds.left,
                    y: self.screens.bounds.top,
                };
                let size = SIZE {
                    cx: self.width,
                    cy: self.height,
                };
                let from = POINT::default();
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let dirty = rect(dirty);
                let info = UPDATELAYEREDWINDOWINFO {
                    cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                    pptDst: &raw const at,
                    psize: &raw const size,
                    hdcSrc: self.back.dc,
                    pptSrc: &raw const from,
                    pblend: &raw const blend,
                    dwFlags: ULW_ALPHA,
                    prcDirty: &raw const dirty,
                    ..Default::default()
                };
                let _ = UpdateLayeredWindowIndirect(hwnd, &raw const info);
            }
        }

        fn paint(&self, hwnd: HWND, bright: &Canvas, dim: &Canvas) {
            // SAFETY: draws within BeginPaint and EndPaint, from canvases
            // the size of the window.
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &raw mut ps);
                let clip = ps.rcPaint;
                let (cw, ch) = (clip.right - clip.left, clip.bottom - clip.top);
                let back = self.back.dc;
                let _ = BitBlt(
                    back,
                    clip.left,
                    clip.top,
                    cw,
                    ch,
                    Some(dim.dc),
                    clip.left,
                    clip.top,
                    SRCCOPY,
                );
                if let Some(selection) = self.selection() {
                    let _ = BitBlt(
                        back,
                        selection.left,
                        selection.top,
                        selection.width(),
                        selection.height(),
                        Some(bright.dc),
                        selection.left,
                        selection.top,
                        SRCCOPY,
                    );
                    let frame = rect(Self::outline(selection));
                    FrameRect(back, &raw const frame, HBRUSH(self.border.0.0));
                    let (text, place) = self.size_label(selection);
                    self.draw_label(&text, place);
                } else {
                    let (text, place) = self.hint();
                    self.draw_label(&text, place);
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
                let _ = EndPaint(hwnd, &raw const ps);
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

    #[expect(clippy::match_same_arms, reason = "one arm per window message")]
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
                WM_PAINT => match &o.behind {
                    Behind::Frozen { bright, dim } => o.paint(hwnd, bright, dim),
                    // Drawn whenever it changes.
                    Behind::Live { .. } => return DefWindowProcW(hwnd, msg, wparam, lparam),
                },
                // Painting covers all of it.
                WM_ERASEBKGND => return LRESULT(1),
                WM_LBUTTONDOWN => {
                    let before = o.drawn();
                    let point = mouse_point(lparam);
                    o.anchor.set(Some(point));
                    o.pointer.set(point);
                    SetCapture(hwnd);
                    o.redraw(hwnd, before);
                }
                WM_MOUSEMOVE => {
                    let point = mouse_point(lparam);
                    if o.anchor.get().is_some() && point != o.pointer.get() {
                        let before = o.drawn();
                        o.pointer.set(point);
                        o.redraw(hwnd, before);
                    } else {
                        o.pointer.set(point);
                    }
                }
                WM_LBUTTONUP => {
                    if let Some(anchor) = o.anchor.get() {
                        let to = mouse_point(lparam);
                        o.finish(pick(anchor, to, o.width, o.height, o.min_drag));
                    }
                    let _ = ReleaseCapture();
                }
                // On release, so that the release doesn't reach the window
                // below, e.g. opening a menu in it.
                WM_RBUTTONDOWN => {}
                WM_RBUTTONUP => o.finish(Pick::Cancel),
                // With Alt held too, as when switching windows is started.
                WM_KEYDOWN | WM_SYSKEYDOWN if wparam.0 == usize::from(VK_ESCAPE.0) => {
                    o.finish(Pick::Cancel);
                }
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
                // Only when the picture no longer matches the screen: a game
                // leaving full screen as the overlay shows sends this too.
                WM_DISPLAYCHANGE => {
                    let now: Vec<Option<Rect>> = o
                        .screens
                        .monitors
                        .iter()
                        .map(|&m| monitor_rect(m))
                        .collect();
                    let before: Vec<Option<Rect>> =
                        o.screens.layout.iter().copied().map(Some).collect();
                    if now != before {
                        o.finish(Pick::Cancel);
                    }
                }
                WM_TIMER | WM_CLOSE => o.finish(Pick::Cancel),
                // Stays where it is, covering its screen pixel for pixel.
                WM_DPICHANGED => {}
                _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
        LRESULT(0)
    }

    /// Covers the screens `over` and waits for the user's choice. `parts`
    /// are their pictures to show frozen, `None` to only dim them. `front`,
    /// the window in front before, is put back in front after, unless the
    /// user switched to another one. Without `parts`, also captures the
    /// screens as soon as something is picked and the overlay can't be seen
    /// anymore.
    fn show(
        over: Screens,
        parts: Option<Vec<Part>>,
        front: HWND,
        hint: &'static str,
    ) -> Result<(Pick, Option<Captured>), String> {
        let failed = || "Couldn't show the screen to choose a region on".to_owned();
        let (width, height) = (over.bounds.width(), over.bounds.height());
        let (back, pixels) = Canvas::new(width, height).ok_or_else(failed)?;
        let behind = match parts {
            Some(parts) => frozen(over.bounds, &parts).ok_or_else(failed)?,
            None => Behind::Live { pixels },
        };
        // SAFETY: plain Win32 calls; the window and everything made for it
        // are destroyed before returning.
        unsafe {
            // In case the process isn't aware of each screen's scale, so
            // that the window covers the screen pixel for pixel.
            let dpi_before =
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let picked = run(over, front, hint, (behind, back));
            if !dpi_before.is_invalid() {
                SetThreadDpiAwarenessContext(dpi_before);
            }
            picked.ok_or_else(failed)
        }
    }

    /// The pictures of the screens `parts`, bright and dimmed, each where its
    /// screen is within `bounds`.
    fn frozen(bounds: Rect, parts: &[Part]) -> Option<Behind> {
        let (width, height) = (bounds.width(), bounds.height());
        let row_width = width as usize;
        let count = row_width * height as usize;
        let (bright, bright_bits) = Canvas::new(width, height)?;
        let (dim, dim_bits) = Canvas::new(width, height)?;
        // SAFETY: each canvas holds `count` pixels, alive as long as it
        // is, and GDI doesn't touch them until after this.
        unsafe {
            let bright = std::slice::from_raw_parts_mut(bright_bits, count);
            let dim = std::slice::from_raw_parts_mut(dim_bits, count);
            // Black where no screen is.
            bright.fill(0);
            dim.fill(0);
            for part in parts {
                let x = (part.bounds.left - bounds.left) as usize;
                let y = (part.bounds.top - bounds.top) as usize;
                let w = part.bounds.width() as usize;
                let rows = part.bright.chunks_exact(w).zip(part.dim.chunks_exact(w));
                for (row, (b, d)) in rows.enumerate() {
                    let start = (y + row) * row_width + x;
                    bright[start..start + w].copy_from_slice(b);
                    dim[start..start + w].copy_from_slice(d);
                }
            }
        }
        Some(Behind::Frozen { bright, dim })
    }

    /// Handles the thread's messages until the user chooses. The code to
    /// quit with, if a quit message came first.
    unsafe fn pump_until_picked(overlay: &Overlay) -> Option<i32> {
        let mut msg = MSG::default();
        while overlay.picked.get().is_none() {
            // SAFETY: `msg` lives for both calls.
            match unsafe { GetMessageW(&raw mut msg, None, 0, 0) }.0 {
                0 => return Some(msg.wParam.0 as i32),
                -1 => return None,
                _ => {
                    // SAFETY: as above.
                    unsafe { DispatchMessageW(&raw const msg) };
                }
            }
        }
        None
    }

    /// Makes the overlay's window over `bounds`, not shown yet; with `live`,
    /// one that can be seen through.
    unsafe fn create_window(bounds: Rect, live: bool) -> Option<HWND> {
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
            RegisterClassExW(&raw const class_info);
            let mut style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
            if live {
                style |= WS_EX_LAYERED;
            }
            let hwnd = CreateWindowExW(
                style,
                class,
                w!("hdrshot region"),
                WS_POPUP,
                bounds.left,
                bounds.top,
                bounds.width(),
                bounds.height(),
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
            Some(hwnd)
        }
    }

    /// Makes the overlay window and runs it until the user chooses.
    unsafe fn run(
        screens: Screens,
        front: HWND,
        hint: &'static str,
        (behind, mut back): (Behind, Canvas),
    ) -> Option<(Pick, Option<Captured>)> {
        let (width, height) = (screens.bounds.width(), screens.bounds.height());
        // SAFETY: see `show`.
        unsafe {
            let live = matches!(behind, Behind::Live { .. });
            let hwnd = create_window(screens.bounds, live)?;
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
            back.select_font(font.into());
            SetBkMode(back.dc, TRANSPARENT);
            SetTextColor(back.dc, COLORREF(0x00ff_ffff));
            let overlay = Rc::new(Overlay {
                width,
                height,
                behind,
                back,
                _font: Object(font.into()),
                border: Object(CreateSolidBrush(COLORREF(0x00ff_ffff)).into()),
                label: Object(CreateSolidBrush(COLORREF(0x0020_2020)).into()),
                gap: scaled(6),
                pad: scaled(4),
                min_drag: scaled(super::MIN_DRAG),
                screens,
                hint,
                anchor: Cell::new(None),
                pointer: Cell::new((0, 0)),
                picked: Cell::new(None),
                active: Cell::new(false),
                watch_focus: Cell::new(false),
            });
            OVERLAY.with(|o| *o.borrow_mut() = Some(overlay.clone()));
            SetTimer(Some(hwnd), TIMER_ID, TIMEOUT_MS, None);
            if let Behind::Live { pixels } = overlay.behind {
                overlay.paint_live(hwnd, pixels, overlay.all());
            }
            let _ = ShowWindow(hwnd, SW_SHOW);
            // Painted at once, not a blank window first.
            let _ = UpdateWindow(hwnd);
            bring_to_front(hwnd);
            overlay.active.set(GetForegroundWindow() == hwnd);
            overlay.watch_focus.set(true);
            // Until the user chooses. Other messages for the thread, such
            // as the shortcut pressed again, are dropped.
            let quit = pump_until_picked(&overlay);
            let _ = KillTimer(Some(hwnd), TIMER_ID);
            let _ = ReleaseCapture();
            let pick = overlay.picked.get().unwrap_or(Pick::Cancel);
            // Before the overlay goes: the window in front before would then
            // take time to draw itself with the focus again.
            let captured = match overlay.behind {
                Behind::Live { pixels } if pick != Pick::Cancel => {
                    overlay.vanish(hwnd, pixels);
                    Some(capture_screens())
                }
                Behind::Live { .. } | Behind::Frozen { .. } => None,
            };
            // Not when the user switched to another window, which cancels.
            let had_focus = GetForegroundWindow() == hwnd;
            let _ = DestroyWindow(hwnd);
            if had_focus && !front.is_invalid() && IsWindow(Some(front)).as_bool() {
                let _ = SetForegroundWindow(front);
            }
            OVERLAY.with(|o| *o.borrow_mut() = None);
            // The thread is asked to end: the loop it runs ends too.
            if let Some(code) = quit {
                PostQuitMessage(code);
            }
            Some((pick, captured))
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
        let min = MIN_DRAG;
        assert_eq!(pick((10, 10), (12, 13), 100, 100, min), Pick::Point(10, 10));
        // Both sides 8 pixels: a box.
        assert_eq!(
            pick((10, 10), (17, 17), 100, 100, min),
            Pick::Area(rect(10, 10, 18, 18))
        );
        assert_eq!(
            pick((40, 40), (10, 50), 100, 100, min),
            Pick::Area(rect(10, 40, 41, 51))
        );
        // Long but thin either way, or one pixel short: a click.
        assert_eq!(pick((10, 10), (90, 11), 100, 100, min), Pick::Point(10, 10));
        assert_eq!(pick((40, 10), (38, 90), 100, 100, min), Pick::Point(40, 10));
        assert_eq!(pick((10, 10), (16, 30), 100, 100, min), Pick::Point(10, 10));
        // Scaled for a screen at 200%.
        assert_eq!(pick((10, 10), (20, 20), 100, 100, 16), Pick::Point(10, 10));
        assert_eq!(
            pick((10, 10), (25, 25), 100, 100, 16),
            Pick::Area(rect(10, 10, 26, 26))
        );
    }

    #[test]
    fn windows_from_the_front() {
        let windows = [
            ("dialog", rect(100, 100, 200, 200)),
            ("game", rect(0, 0, 1920, 1080)),
            ("other", rect(-1920, 0, 0, 1080)),
        ];
        let name = |point| window_at(&windows, point).map(|(name, _)| name);
        assert_eq!(name((150, 150)), Some("dialog"));
        assert_eq!(
            window_at(&windows, (150, 150)),
            Some(("dialog", rect(100, 100, 200, 200)))
        );
        // Right and bottom edges are outside.
        assert_eq!(name((200, 150)), Some("game"));
        assert_eq!(name((0, 0)), Some("game"));
        assert_eq!(name((-1, 500)), Some("other"));
        assert_eq!(name((1920, 500)), None);
        assert_eq!(window_at::<&str>(&[], (0, 0)), None);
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
        assert_eq!(bright[1], white * 0x0001_0101);
        assert!(
            bright[2] >> 16 > white && bright[2].trailing_zeros() >= 16,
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
