//! The viewer's window on Windows: a borderless window covering one
//! screen, drawn with Direct3D 11 into a half-float swap chain in the
//! scRGB colour space, which Windows composes HDR in.
//!
//! Input is read from the thread's message queue in [`show`]'s loop, so
//! the window procedure keeps no state. Images are decoded on a thread of
//! their own, the next and previous ones ahead of time.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use rayon::prelude::*;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP, ID3DBlob,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
    D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD,
    D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_COMPARISON_NEVER,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_FILTER, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_FILTER_MIN_MAG_POINT_MIP_LINEAR, D3D11_RENDER_TARGET_BLEND_DESC,
    D3D11_RESOURCE_MISC_GENERATE_MIPS, D3D11_SAMPLER_DESC, D3D11_SDK_VERSION,
    D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_VIEWPORT, D3D11CreateDevice, ID3D11BlendState, ID3D11Buffer, ID3D11Device,
    ID3D11DeviceContext, ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState,
    ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
};
use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709,
    DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_MWA_NO_ALT_ENTER,
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIAdapter, IDXGIDevice,
    IDXGIFactory1, IDXGIFactory2, IDXGIOutput6, IDXGISwapChain1, IDXGISwapChain3,
};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER,
    DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW,
    FW_NORMAL, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    MonitorFromWindow, OUT_DEFAULT_PRECIS, ScreenToClient, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT, ValidateRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWL_STYLE,
    GetClientRect, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowLongPtrW,
    GetWindowRect, HWND_TOP, IDC_ARROW, IsZoomed, KillTimer, LoadCursorW, LoadIconW, MSG,
    PostMessageW, PostQuitMessage, RegisterClassExW, SW_RESTORE, SW_SHOW, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SetForegroundWindow, SetTimer, SetWindowLongPtrW,
    SetWindowPos, SetWindowTextW, ShowWindow, WINDOW_STYLE, WM_APP, WM_CLOSE, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVE, WM_PAINT, WM_QUIT, WM_SIZE, WM_SYSKEYDOWN,
    WM_TIMER, WNDCLASSEXW, WS_EX_APPWINDOW, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
};
use windows::core::{BOOL, HSTRING, Interface, PCSTR, PCWSTR, s, w};

use super::{Action, Camera, Display, Shown, Tone, ViewOptions, Viewed, ZOOM_STEP};
use crate::color::{SCRGB_WHITE_NITS, srgb_decode};
use crate::{ScRgbImage, input, light_levels, resize, sdr_rgb8};

/// Posted to the window: an image was decoded.
const WM_LOADED: u32 = WM_APP + 1;
/// Posted by the window procedure: redraw, close, the size or the
/// display changed.
const WM_REDRAW: u32 = WM_APP + 2;
const WM_CLOSED: u32 = WM_APP + 3;
const WM_RESIZED: u32 = WM_APP + 4;
const WM_DISPLAY: u32 = WM_APP + 5;

/// The timer that hides the info line.
const INFO_TIMER: usize = 1;
/// How long the info line shows after opening or stepping to an image.
const INFO_TIME: Duration = Duration::from_millis(2500);
/// A drag shorter than this, in pixels, is a click.
const CLICK_SLOP: i32 = 5;
/// The largest texture Direct3D 11 takes on every GPU.
const MAX_TEXTURE: u32 = 16_384;
/// SDR white when Windows doesn't say, in scRGB: 200 nits.
const DEFAULT_SDR_WHITE: f32 = 2.5;
/// Peak when the display doesn't say, in scRGB: 1,000 nits.
const DEFAULT_PEAK: f32 = 12.5;

/// Whether a viewer is open in this process: they share the GPU objects
/// (see [`Shared`]), whose drawing context serves one thread at a time.
static OPEN: AtomicBool = AtomicBool::new(false);

/// See [`super::show`].
pub fn show(files: Vec<PathBuf>, start: usize, options: &ViewOptions) -> Result<Viewed, String> {
    if OPEN.swap(true, Ordering::AcqRel) {
        return Err("The HDR viewer is already open".to_owned());
    }
    let result = show_dpi_aware(files, start, options);
    OPEN.store(false, Ordering::Release);
    result
}

fn show_dpi_aware(
    files: Vec<PathBuf>,
    start: usize,
    options: &ViewOptions,
) -> Result<Viewed, String> {
    // SAFETY: sets this thread's DPI awareness, put back below, so the
    // window covers its screen pixel for pixel.
    let before =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let result = run(files, start, options);
    if !before.is_invalid() {
        // SAFETY: as above.
        unsafe { SetThreadDpiAwarenessContext(before) };
    }
    result
}

fn run(files: Vec<PathBuf>, start: usize, options: &ViewOptions) -> Result<Viewed, String> {
    let failed = |e: windows::core::Error| format!("Couldn't open the HDR viewer: {e}");
    let monitor = start_monitor();
    let (screen, work) =
        monitor_rects(monitor).ok_or_else(|| "Couldn't find the screen".to_owned())?;
    let windowed = window_rect_in(work);
    let rect = if options.full_screen {
        screen
    } else {
        windowed
    };
    // SAFETY: the window is destroyed before returning.
    let hwnd = unsafe { create_window(rect, options.full_screen) }.map_err(failed)?;
    let viewer = Viewer::new(hwnd, monitor, files, start, *options).map(|mut v| {
        v.windowed = windowed;
        v
    });
    let result = match viewer {
        Ok(mut viewer) => {
            viewer.request();
            viewer.render();
            // SAFETY: shows the window made above.
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
            }
            viewer.pump();
            Ok(Viewed {
                index: viewer.index,
                full_screen: viewer.full_screen(),
            })
        }
        Err(e) => Err(failed(e)),
    };
    // SAFETY: the window made above, no longer used.
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
    result
}

/// The screen the viewer opens on: that of the window in front, the app
/// or the terminal it was started from, else the pointer's.
fn start_monitor() -> HMONITOR {
    // SAFETY: plain queries.
    unsafe {
        let front = GetForegroundWindow();
        if !front.is_invalid() {
            return MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST);
        }
        let mut point = POINT::default();
        let _ = GetCursorPos(&raw mut point);
        MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST)
    }
}

/// The whole screen and the part of it apps use, without the taskbar.
fn monitor_rects(monitor: HMONITOR) -> Option<(RECT, RECT)> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` has its size set.
    unsafe { GetMonitorInfoW(monitor, &raw mut info) }
        .as_bool()
        .then_some((info.rcMonitor, info.rcWork))
}

/// The window, when not full screen: most of `work`, centred.
fn window_rect_in(work: RECT) -> RECT {
    let (w, h) = (work.right - work.left, work.bottom - work.top);
    let (ww, wh) = (w * 4 / 5, h * 4 / 5);
    let left = work.left + (w - ww) / 2;
    let top = work.top + (h - wh) / 2;
    RECT {
        left,
        top,
        right: left + ww,
        bottom: top + wh,
    }
}

/// The window styles of each mode.
fn style(full_screen: bool) -> WINDOW_STYLE {
    if full_screen {
        WS_POPUP
    } else {
        WS_OVERLAPPEDWINDOW
    }
}

/// Makes the viewer's window at `rect`, not shown yet.
unsafe fn create_window(rect: RECT, full_screen: bool) -> windows::core::Result<HWND> {
    // SAFETY: plain Win32 calls with valid arguments.
    unsafe {
        let instance = HINSTANCE(GetModuleHandleW(PCWSTR::null())?.0);
        let class = w!("hdrshot viewer");
        let class_info = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            // Double-clicks switch full screen.
            style: CS_DBLCLKS,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            // The app's icon, if the program has one.
            hIcon: LoadIconW(Some(instance), PCWSTR(std::ptr::without_provenance(1)))
                .unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        // Fails harmlessly when the class exists from an earlier time.
        RegisterClassExW(&raw const class_info);
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            class,
            w!("hdrshot viewer"),
            style(full_screen),
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            None,
            None,
            Some(instance),
            None,
        )?;
        // Opens and closes at once, as photo viewers do.
        let off = BOOL::from(true);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const off).cast(),
            size_of::<BOOL>() as u32,
        );
        Ok(hwnd)
    }
}

/// Passes what the viewer handles on to its loop, as posted messages.
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let post = |message| {
        // SAFETY: posts to this window.
        let _ = unsafe { PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(0)) };
        LRESULT(0)
    };
    match msg {
        WM_PAINT => {
            // SAFETY: marks the window as painted; the loop draws it.
            let _ = unsafe { ValidateRect(Some(hwnd), None) };
            post(WM_REDRAW)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_CLOSE => post(WM_CLOSED),
        // After a drag of the window's edge or title bar too, as what is
        // posted during it goes to the drag's own loop.
        WM_SIZE | WM_MOVE | WM_EXITSIZEMOVE => post(WM_RESIZED),
        // On a screen with another scale, the window takes the size Windows
        // suggests; full screen, it keeps covering its screen.
        WM_DPICHANGED => {
            // SAFETY: Windows passes the suggested place with the message.
            unsafe {
                let style = WINDOW_STYLE(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32);
                let suggested = &*(lparam.0 as *const RECT);
                if !style.contains(WS_POPUP) {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        suggested.left,
                        suggested.top,
                        suggested.right - suggested.left,
                        suggested.bottom - suggested.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => post(WM_DISPLAY),
        // SAFETY: the default handling, as for any message.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// An image decoded for the viewer, as the GPU takes it.
struct Prepared {
    index: usize,
    /// The display state it was made for; see [`Viewer::generation`].
    generation: u32,
    result: Result<Pixels, String>,
}

struct Pixels {
    width: u32,
    height: u32,
    /// RGBA half floats, linear, alpha 1.
    rgba: Vec<u16>,
    /// What the image is; see [`Look`].
    look: Look,
    /// How long reading and decoding it took.
    took: Duration,
}

/// What decides how bright an image shows, applied when drawing so a
/// change of screen or SDR white needs no new decode.
#[derive(Clone, Copy)]
struct Look {
    /// Whether the image is HDR.
    hdr: bool,
    /// The image's own SDR white in nits, for gain map photos.
    white: Option<f32>,
    /// Its brightest channel, in scRGB, as decoded.
    max: f32,
}

impl Look {
    /// The multiplier for its pixels on `display`, which the texture was
    /// made for: HDR pixels are scaled there, SDR ones are final.
    fn scale(&self, display: &Display) -> f32 {
        if display.hdr {
            super::hdr_scale(self.hdr, self.white, display)
        } else {
            1.0
        }
    }
}

/// What the loader is asked for: these images, in this order, made for
/// a display that shows HDR or not. `dropped` are images the viewer let
/// go of since its last request, so the loader makes them again if they
/// are wanted again; the others it sent are not made twice.
struct Wanted {
    generation: u32,
    display: Display,
    indices: Vec<usize>,
    dropped: Vec<usize>,
}

/// Starts the thread that decodes images; it ends when `Sender` is
/// dropped.
fn start_loader(
    hwnd: HWND,
    files: Vec<PathBuf>,
    options: ViewOptions,
) -> (Sender<Wanted>, Receiver<Prepared>) {
    let (wanted_tx, wanted_rx) = channel::<Wanted>();
    let (done_tx, done_rx) = channel();
    let window = hwnd.0 as isize;
    std::thread::spawn(move || {
        let mut wanted: Option<Wanted> = None;
        let mut book = super::Requests::default();
        loop {
            // Every request counts, for what it dropped; the newest says
            // what is wanted.
            loop {
                match wanted_rx.try_recv() {
                    Ok(w) => {
                        book.take(w.generation, &w.indices, &w.dropped);
                        wanted = Some(w);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            let (Some(index), Some(w)) = (book.next(), &wanted) else {
                match wanted_rx.recv() {
                    Ok(w) => {
                        book.take(w.generation, &w.indices, &w.dropped);
                        wanted = Some(w);
                    }
                    Err(_) => return,
                }
                continue;
            };
            let generation = w.generation;
            book.sent(index);
            let Some(file) = files.get(index) else {
                continue;
            };
            let result = prepare_timed(file, &options, &w.display);
            let prepared = Prepared {
                index,
                generation,
                result,
            };
            if done_tx.send(prepared).is_err() {
                return;
            }
            // SAFETY: posts to the viewer's window, if it is still there.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(window as *mut _)),
                    WM_LOADED,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    });
    (wanted_tx, done_rx)
}

/// Decodes `path` and makes the pixels the viewer draws on `display`.
fn prepare_timed(
    path: &std::path::Path,
    options: &ViewOptions,
    display: &Display,
) -> Result<Pixels, String> {
    let start = Instant::now();
    prepare(path, options, display).map(|mut p| {
        p.took = start.elapsed();
        p
    })
}

fn prepare(
    path: &std::path::Path,
    options: &ViewOptions,
    display: &Display,
) -> Result<Pixels, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let image = input::decode_to_show(&bytes, &options.input).map_err(|e| e.to_string())?;
    drop(bytes);
    // The SDR picture needs the full light levels; HDR only the peak.
    let levels = if display.hdr {
        crate::LightLevels {
            max: brightest(&image),
            average: 0.0,
            p999: 0.0,
        }
    } else {
        light_levels(&image)
    };
    let image = fit_texture(image);
    let look = Look {
        hdr: image.hdr,
        white: image.sdr_white,
        max: levels.max / SCRGB_WHITE_NITS,
    };
    let rgba = if display.hdr {
        hdr_pixels(&image)
    } else {
        sdr_pixels(&image, &levels, options)
    };
    Ok(Pixels {
        width: image.width,
        height: image.height,
        rgba,
        look,
        took: Duration::ZERO,
    })
}

/// The brightest channel of any pixel, in nits.
fn brightest(image: &ScRgbImage) -> f32 {
    image
        .pixels
        .par_iter()
        .map(|p| p[0].max(p[1]).max(p[2]))
        .reduce(|| 0.0, f32::max)
        * SCRGB_WHITE_NITS
}

/// `image`, made smaller if the GPU can't take it whole.
fn fit_texture(image: ScRgbImage) -> ScRgbImage {
    if image.width <= MAX_TEXTURE && image.height <= MAX_TEXTURE {
        return image;
    }
    let (w, h) = resize::fit_box(image.width, image.height, MAX_TEXTURE, MAX_TEXTURE);
    resize::resize(&image, w, h)
}

/// The image's scRGB as is, as half floats; transparent parts over black.
/// Negative values, colours outside BT.709, are kept: scRGB has them.
fn hdr_pixels(image: &ScRgbImage) -> Vec<u16> {
    let alpha = image.alpha.as_deref();
    let mut out = vec![0u16; image.pixels.len() * 4];
    out.par_chunks_mut(4).enumerate().for_each(|(i, o)| {
        let a = alpha.map_or(1.0, |a| a[i]);
        let p = image.pixels[i];
        o[0] = half::f16::from_f32(p[0] * a).to_bits();
        o[1] = half::f16::from_f32(p[1] * a).to_bits();
        o[2] = half::f16::from_f32(p[2] * a).to_bits();
        o[3] = half::f16::ONE.to_bits();
    });
    out
}

/// The tone-mapped SDR picture, as the SDR outputs are made, linear.
fn sdr_pixels(image: &ScRgbImage, levels: &crate::LightLevels, options: &ViewOptions) -> Vec<u16> {
    let rgb = sdr_rgb8(image, levels, &options.sdr);
    let table: Vec<u16> = (0..=255u8)
        .map(|v| half::f16::from_f32(srgb_decode(f32::from(v) / 255.0)).to_bits())
        .collect();
    let mut out = vec![0u16; image.pixels.len() * 4];
    out.par_chunks_mut(4)
        .zip(rgb.par_chunks(3))
        .for_each(|(o, c)| {
            o[0] = table[c[0] as usize];
            o[1] = table[c[1] as usize];
            o[2] = table[c[2] as usize];
            o[3] = half::f16::ONE.to_bits();
        });
    out
}

/// Where the display state comes from: DXGI for HDR and the peak, the
/// display configuration for SDR white. A new factory each time, as one
/// keeps what it read first.
fn display_of(monitor: HMONITOR) -> Display {
    let mut display = Display {
        hdr: false,
        peak: DEFAULT_PEAK,
        sdr_white: crate::capture::region::imp::sdr_white(monitor).unwrap_or(DEFAULT_SDR_WHITE),
    };
    // SAFETY: plain DXGI queries.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return display;
        };
        let mut a = 0;
        while let Ok(adapter) = factory.EnumAdapters1(a) {
            let mut o = 0;
            while let Ok(output) = adapter.EnumOutputs(o) {
                o += 1;
                let Ok(desc) = output.cast::<IDXGIOutput6>().and_then(|o| o.GetDesc1()) else {
                    continue;
                };
                if desc.Monitor == monitor {
                    display.hdr = desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
                    if desc.MaxLuminance > 0.0 {
                        display.peak = desc.MaxLuminance / SCRGB_WHITE_NITS;
                    }
                    return display;
                }
            }
            a += 1;
        }
    }
    display
}

/// The GPU objects that draw the viewer.
struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swap_chain: IDXGISwapChain1,
    target: Option<ID3D11RenderTargetView>,
    /// The swap chain's size.
    size: (u32, u32),
    vertex: ID3D11VertexShader,
    image_shader: ID3D11PixelShader,
    text_shader: ID3D11PixelShader,
    smooth: ID3D11SamplerState,
    sharp: ID3D11SamplerState,
    blend: ID3D11BlendState,
    params: ID3D11Buffer,
}

/// The shaders: a rectangle from four vertices, the image with its tone,
/// and the info line's text, its coverage in the texture's red channel.
const SHADERS: &str = r"
cbuffer Params : register(b0) {
    float4 dest;  // left, top, right, bottom in clip space
    float4 tone;  // scale, knee, source peak, target peak
    float4 text;  // brightness of white text, backdrop opacity
};
Texture2D picture : register(t0);
SamplerState picked : register(s0);
struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
V vs(uint id : SV_VertexID) {
    float2 t = float2(id & 1, id >> 1);
    V v;
    v.uv = t;
    v.pos = float4(lerp(dest.x, dest.z, t.x), lerp(dest.y, dest.w, t.y), 0, 1);
    return v;
}
float roll(float v) {
    float knee = tone.y, src = tone.z, tgt = tone.w;
    if (v <= knee || src <= tgt) return v;
    float ro = tgt - knee, ri = src - knee;
    if (ro <= 0) return tgt;
    float x = (v - knee) / ro, w = ri / ro;
    return knee + ro * x * (1 + x / (w * w)) / (1 + x);
}
float4 image(V v) : SV_Target {
    float3 c = picture.Sample(picked, v.uv).rgb * tone.x;
    float m = max(c.r, max(c.g, c.b));
    if (m > tone.y) c *= roll(m) / m;
    return float4(c, 1);
}
float4 label(V v) : SV_Target {
    float a = picture.Sample(picked, v.uv).r;
    float o = text.y + (1 - text.y) * a;
    return float4(text.xxx * a, o);
}
";

/// The constant buffer, as `Params` above.
#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    dest: [f32; 4],
    tone: [f32; 4],
    text: [f32; 4],
}

fn compile(entry: PCSTR, target: PCSTR) -> windows::core::Result<Vec<u8>> {
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    // SAFETY: the source lives through the call; the blobs are read
    // within their sizes.
    unsafe {
        let compiled = D3DCompile(
            SHADERS.as_ptr().cast(),
            SHADERS.len(),
            s!("viewer"),
            None,
            None,
            entry,
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &raw mut code,
            Some(&raw mut errors),
        );
        if let Err(e) = compiled {
            let detail = errors.map_or_else(String::new, |b| {
                let bytes = std::slice::from_raw_parts(
                    b.GetBufferPointer().cast::<u8>(),
                    b.GetBufferSize(),
                );
                String::from_utf8_lossy(bytes).into_owned()
            });
            return Err(windows::core::Error::new(e.code(), detail));
        }
        let code = code.ok_or_else(windows::core::Error::empty)?;
        Ok(
            std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize())
                .to_vec(),
        )
    }
}

fn sampler(
    device: &ID3D11Device,
    filter: D3D11_FILTER,
) -> windows::core::Result<ID3D11SamplerState> {
    let desc = D3D11_SAMPLER_DESC {
        Filter: filter,
        AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
        ComparisonFunc: D3D11_COMPARISON_NEVER,
        MaxLOD: f32::MAX,
        ..Default::default()
    };
    let mut out = None;
    // SAFETY: valid description and out pointer.
    unsafe { device.CreateSamplerState(&raw const desc, Some(&raw mut out))? };
    out.ok_or_else(windows::core::Error::empty)
}

/// The GPU objects that outlive a viewer: making them loads the graphics
/// driver and compiles the shaders, which takes a while the first time, so
/// [`warm_up`] makes them ahead and each viewer reuses them.
#[derive(Clone)]
struct Shared {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    vertex: ID3D11VertexShader,
    image_shader: ID3D11PixelShader,
    text_shader: ID3D11PixelShader,
    smooth: ID3D11SamplerState,
    sharp: ID3D11SamplerState,
    blend: ID3D11BlendState,
    params: ID3D11Buffer,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

/// The shared GPU objects, made on first use and again if the GPU was
/// reset or removed (a driver update, say).
fn shared() -> windows::core::Result<Shared> {
    let mut slot = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(shared) = slot.as_ref()
        // SAFETY: a plain query on a live device.
        && unsafe { shared.device.GetDeviceRemovedReason() }.is_ok()
    {
        return Ok(shared.clone());
    }
    let shared = Shared::new()?;
    *slot = Some(shared.clone());
    Ok(shared)
}

/// See [`super::warm_up`].
pub fn warm_up() {
    let _ = shared();
}

impl Shared {
    fn new() -> windows::core::Result<Self> {
        let (device, context) = create_device()?;
        let vs = compile(s!("vs"), s!("vs_4_0"))?;
        let ps_image = compile(s!("image"), s!("ps_4_0"))?;
        let ps_text = compile(s!("label"), s!("ps_4_0"))?;
        let (mut vertex, mut image_shader, mut text_shader) = (None, None, None);
        let mut params = None;
        // SAFETY: valid bytecode, descriptions and out pointers.
        unsafe {
            device.CreateVertexShader(&vs, None, Some(&raw mut vertex))?;
            device.CreatePixelShader(&ps_image, None, Some(&raw mut image_shader))?;
            device.CreatePixelShader(&ps_text, None, Some(&raw mut text_shader))?;
            let desc = D3D11_BUFFER_DESC {
                ByteWidth: size_of::<Params>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            device.CreateBuffer(&raw const desc, None, Some(&raw mut params))?;
        }
        let none = windows::core::Error::empty;
        Ok(Self {
            smooth: sampler(&device, D3D11_FILTER_MIN_MAG_MIP_LINEAR)?,
            sharp: sampler(&device, D3D11_FILTER_MIN_MAG_POINT_MIP_LINEAR)?,
            blend: blend_state(&device)?,
            device,
            context,
            vertex: vertex.ok_or_else(none)?,
            image_shader: image_shader.ok_or_else(none)?,
            text_shader: text_shader.ok_or_else(none)?,
            params: params.ok_or_else(none)?,
        })
    }
}

impl Gpu {
    fn new(hwnd: HWND, size: (u32, u32)) -> windows::core::Result<Self> {
        let Shared {
            device,
            context,
            vertex,
            image_shader,
            text_shader,
            smooth,
            sharp,
            blend,
            params,
        } = shared()?;
        let swap_chain = create_swap_chain(&device, hwnd, size)?;
        let mut gpu = Self {
            device,
            context,
            swap_chain,
            target: None,
            size,
            vertex,
            image_shader,
            text_shader,
            smooth,
            sharp,
            blend,
            params,
        };
        gpu.make_target()?;
        Ok(gpu)
    }

    fn make_target(&mut self) -> windows::core::Result<()> {
        // SAFETY: the swap chain's first buffer, a texture.
        unsafe {
            let buffer: ID3D11Texture2D = self.swap_chain.GetBuffer(0)?;
            let mut target = None;
            self.device
                .CreateRenderTargetView(&buffer, None, Some(&raw mut target))?;
            self.target = target;
        }
        Ok(())
    }

    fn resize(&mut self, size: (u32, u32)) -> windows::core::Result<()> {
        if size == self.size && self.target.is_some() {
            return Ok(());
        }
        self.size = size;
        self.target = None;
        // SAFETY: no view of the buffers is left.
        unsafe {
            self.context.OMSetRenderTargets(None, None);
            self.swap_chain.ResizeBuffers(
                0,
                size.0.max(1),
                size.1.max(1),
                DXGI_FORMAT_UNKNOWN,
                DXGI_SWAP_CHAIN_FLAG(0),
            )?;
        }
        self.make_target()
    }

    /// A texture of `pixels`, `bytes` each, with mipmaps if `mips`.
    fn texture(
        &self,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
        (data, bytes): (*const core::ffi::c_void, u32),
        mips: bool,
    ) -> windows::core::Result<ID3D11ShaderResourceView> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: u32::from(!mips),
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: if mips {
                (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32
            } else {
                D3D11_BIND_SHADER_RESOURCE.0 as u32
            },
            MiscFlags: if mips {
                D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32
            } else {
                0
            },
            ..Default::default()
        };
        let mut texture: Option<ID3D11Texture2D> = None;
        let mut view = None;
        // SAFETY: `data` holds `height` rows of `width * bytes`.
        unsafe {
            if mips {
                self.device
                    .CreateTexture2D(&raw const desc, None, Some(&raw mut texture))?;
                let texture = texture.as_ref().ok_or_else(windows::core::Error::empty)?;
                self.context
                    .UpdateSubresource(texture, 0, None, data, width * bytes, 0);
            } else {
                let init = D3D11_SUBRESOURCE_DATA {
                    pSysMem: data,
                    SysMemPitch: width * bytes,
                    SysMemSlicePitch: 0,
                };
                self.device.CreateTexture2D(
                    &raw const desc,
                    Some(&raw const init),
                    Some(&raw mut texture),
                )?;
            }
            let texture = texture.ok_or_else(windows::core::Error::empty)?;
            self.device
                .CreateShaderResourceView(&texture, None, Some(&raw mut view))?;
            let view = view.ok_or_else(windows::core::Error::empty)?;
            if mips {
                self.context.GenerateMips(&view);
            }
            Ok(view)
        }
    }

    /// Draws the rectangle `params.dest` with `shader` sampling `view`.
    fn draw(
        &self,
        shader: &ID3D11PixelShader,
        view: &ID3D11ShaderResourceView,
        sampler: &ID3D11SamplerState,
        params: &Params,
        blend: bool,
    ) {
        // SAFETY: GPU objects made by this device; `params` matches the
        // buffer's size.
        unsafe {
            let c = &self.context;
            c.UpdateSubresource(
                &self.params,
                0,
                None,
                std::ptr::from_ref(params).cast(),
                0,
                0,
            );
            c.PSSetShader(shader, None);
            c.PSSetShaderResources(0, Some(&[Some(view.clone())]));
            c.PSSetSamplers(0, Some(&[Some(sampler.clone())]));
            c.OMSetBlendState(blend.then_some(&self.blend), None, u32::MAX);
            c.Draw(4, 0);
        }
    }

    /// Starts a frame of `size`: black, ready to draw on.
    fn begin(&self, size: (u32, u32)) {
        let Some(target) = &self.target else { return };
        // SAFETY: GPU objects made by this device.
        unsafe {
            let c = &self.context;
            c.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            c.ClearRenderTargetView(target, &[0.0, 0.0, 0.0, 1.0]);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: size.0 as f32,
                Height: size.1 as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.IASetInputLayout(None);
            c.VSSetShader(&self.vertex, None);
            c.VSSetConstantBuffers(0, Some(&[Some(self.params.clone())]));
            c.PSSetConstantBuffers(0, Some(&[Some(self.params.clone())]));
        }
    }

    /// Shows the frame drawn; false if the GPU was reset or removed, as
    /// by a driver update, and everything must be made again.
    fn present(&self) -> bool {
        // SAFETY: presents the frame drawn.
        let result = unsafe { self.swap_chain.Present(1, DXGI_PRESENT(0)) };
        result != DXGI_ERROR_DEVICE_REMOVED && result != DXGI_ERROR_DEVICE_RESET
    }
}

impl Drop for Gpu {
    /// The shared context lets go of this viewer's swap chain and images.
    fn drop(&mut self) {
        // SAFETY: resets the context's bindings; nothing draws meanwhile.
        unsafe {
            self.context.ClearState();
            self.context.Flush();
        }
    }
}

fn create_device() -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    // SAFETY: valid out pointers.
    unsafe {
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            D3D_DRIVER_TYPE_HARDWARE,
            windows::Win32::Foundation::HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&raw mut device),
            None,
            Some(&raw mut context),
        )?;
    }
    let none = windows::core::Error::empty;
    Ok((device.ok_or_else(none)?, context.ok_or_else(none)?))
}

/// A flip-model swap chain of half floats in scRGB, which Windows shows
/// in HDR when HDR is on and as SDR (0 to 1) when it is off.
fn create_swap_chain(
    device: &ID3D11Device,
    hwnd: HWND,
    size: (u32, u32),
) -> windows::core::Result<IDXGISwapChain1> {
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: size.0.max(1),
        Height: size.1.max(1),
        Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
        AlphaMode: DXGI_ALPHA_MODE_IGNORE,
        ..Default::default()
    };
    // SAFETY: valid device, window and description.
    unsafe {
        let factory: IDXGIFactory2 = device.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
        let swap_chain =
            factory.CreateSwapChainForHwnd(device, hwnd, &raw const desc, None, None)?;
        // Alt+Enter would switch to exclusive full screen.
        let _ = factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER);
        // Half floats are scRGB by default too; this only says so.
        if let Ok(three) = swap_chain.cast::<IDXGISwapChain3>() {
            let _ = three.SetColorSpace1(DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709);
        }
        Ok(swap_chain)
    }
}

/// Premultiplied alpha, for the info line over the image.
fn blend_state(device: &ID3D11Device) -> windows::core::Result<ID3D11BlendState> {
    let mut desc = D3D11_BLEND_DESC::default();
    desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
        BlendEnable: true.into(),
        SrcBlend: D3D11_BLEND_ONE,
        DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
        BlendOp: D3D11_BLEND_OP_ADD,
        SrcBlendAlpha: D3D11_BLEND_ONE,
        DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
        BlendOpAlpha: D3D11_BLEND_OP_ADD,
        RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
    };
    let mut out = None;
    // SAFETY: valid description and out pointer.
    unsafe { device.CreateBlendState(&raw const desc, Some(&raw mut out))? };
    out.ok_or_else(windows::core::Error::empty)
}

/// The info line drawn by GDI: white text, centred, in BGRA, `width` wide.
fn text_strip(lines: &[&str], width: u32, dpi: u32) -> Option<(Vec<u8>, u32)> {
    let line_height = 26 * dpi / 96;
    let height = line_height * lines.len() as u32 + 12 * dpi / 96;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: the bitmap and DC are made, used and freed here; the bits
    // are read within the bitmap's size while it lives.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(
            Some(dc),
            &raw const info,
            DIB_RGB_COLORS,
            &raw mut bits,
            None,
            0,
        )
        .ok()?;
        let old = SelectObject(dc, bitmap.into());
        let font = CreateFontW(
            -(14 * dpi as i32 / 96),
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let old_font = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, windows::Win32::Foundation::COLORREF(0x00ff_ffff));
        let top = 6 * dpi / 96;
        for (i, line) in lines.iter().enumerate() {
            let y = (top + line_height * i as u32) as i32;
            let mut rect = RECT {
                left: 16,
                top: y,
                right: width as i32 - 16,
                bottom: y + line_height as i32,
            };
            let mut text: Vec<u16> = line.encode_utf16().collect();
            DrawTextW(
                dc,
                &mut text,
                &raw mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
        }
        let len = (width * height * 4) as usize;
        let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec();
        SelectObject(dc, old_font);
        let _ = DeleteObject(font.into());
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        Some((pixels, height))
    }
}

/// The image on the GPU and what goes with it.
struct Loaded {
    view: ID3D11ShaderResourceView,
    size: (u32, u32),
    look: Look,
    took: Duration,
}

/// Whether the viewer is full screen, and how it got so.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Window,
    /// Opened full screen.
    Full,
    /// Switched to full screen in the viewer: Escape goes back to the
    /// window.
    FullSwitched,
}

/// The viewer's state, on the window's thread.
struct Viewer {
    hwnd: HWND,
    monitor: HMONITOR,
    gpu: Gpu,
    files: Vec<PathBuf>,
    index: usize,
    display: Display,
    /// Bumped when the display changes between HDR and SDR, so images
    /// made for the old state are made again.
    generation: u32,
    wanted: Sender<Wanted>,
    done: Receiver<Prepared>,
    /// The image shown and its neighbours once decoded and on the GPU,
    /// or why they can't be shown. The loader makes each once, so they
    /// are kept while they stay neighbours.
    loaded: HashMap<usize, Result<Loaded, String>>,
    /// Images let go of since the last request; see [`Wanted::dropped`].
    dropped: Vec<usize>,
    /// How often in a row the GPU was lost; see [`Viewer::recover`].
    lost: u32,
    camera: Camera,
    roll_off: bool,
    pinned_info: bool,
    info_until: Option<Instant>,
    /// The info line's texture and the text it shows.
    strip: Option<(ID3D11ShaderResourceView, (u32, u32), String)>,
    screen: Screen,
    /// Where the window goes when full screen is switched off.
    windowed: RECT,
    /// Where the left button went down and whether it moved since.
    press: Option<((i32, i32), bool)>,
    pointer: (i32, i32),
    closed: bool,
}

impl Viewer {
    fn new(
        hwnd: HWND,
        monitor: HMONITOR,
        files: Vec<PathBuf>,
        index: usize,
        options: ViewOptions,
    ) -> windows::core::Result<Self> {
        // Decoding starts first, while the GPU gets ready.
        let display = display_of(monitor);
        let (wanted, done) = start_loader(hwnd, files.clone(), options);
        let _ = wanted.send(Wanted {
            generation: 0,
            display,
            indices: vec![index],
            dropped: Vec::new(),
        });
        let gpu = Gpu::new(hwnd, client_size(hwnd))?;
        Ok(Self {
            hwnd,
            monitor,
            gpu,
            files,
            index,
            display,
            generation: 0,
            wanted,
            done,
            loaded: HashMap::new(),
            dropped: Vec::new(),
            lost: 0,
            camera: Camera::default(),
            roll_off: false,
            pinned_info: false,
            info_until: None,
            strip: None,
            screen: if options.full_screen {
                Screen::Full
            } else {
                Screen::Window
            },
            windowed: RECT::default(),
            press: None,
            pointer: (0, 0),
            closed: false,
        })
    }

    fn full_screen(&self) -> bool {
        self.screen != Screen::Window
    }

    /// Handles messages until the viewer closes.
    fn pump(&mut self) {
        let mut msg = MSG::default();
        while !self.closed {
            // SAFETY: `msg` lives for the call.
            match unsafe { GetMessageW(&raw mut msg, None, 0, 0) }.0 {
                0 | -1 => {
                    if msg.message == WM_QUIT {
                        // Passed on to the thread's own loop, if any.
                        // SAFETY: posts a message to this thread.
                        unsafe { PostQuitMessage(msg.wParam.0 as i32) };
                    }
                    return;
                }
                _ => {}
            }
            if msg.hwnd != self.hwnd || !self.handle(&msg) {
                // SAFETY: as above.
                unsafe { DispatchMessageW(&raw const msg) };
            }
        }
    }

    /// Handles `msg` if it is one of the viewer's; whether it was.
    fn handle(&mut self, msg: &MSG) -> bool {
        let point = (
            i32::from((msg.lParam.0 & 0xffff) as u16 as i16),
            i32::from(((msg.lParam.0 >> 16) & 0xffff) as u16 as i16),
        );
        match msg.message {
            WM_SYSKEYDOWN if msg.wParam.0 == usize::from(VK_RETURN.0) => {
                self.act(Action::FullScreen);
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let Some(action) = super::key_action(msg.wParam.0 as u16) else {
                    return msg.message == WM_KEYDOWN;
                };
                self.act(action);
            }
            WM_MOUSEWHEEL => {
                let notches = f32::from((msg.wParam.0 >> 16) as u16 as i16) / 120.0;
                // Wheel positions are on the screen.
                let mut p = POINT {
                    x: point.0,
                    y: point.1,
                };
                // SAFETY: converts a point for this window.
                let _ = unsafe { ScreenToClient(self.hwnd, &raw mut p) };
                let at = (p.x as f32, p.y as f32);
                self.zoom(ZOOM_STEP.powf(notches), at);
            }
            WM_LBUTTONDOWN => {
                self.press = Some((point, false));
                self.pointer = point;
                // SAFETY: captures the mouse for this window while dragging.
                unsafe { SetCapture(self.hwnd) };
            }
            WM_MOUSEMOVE => self.drag(point),
            WM_LBUTTONUP => self.release(),
            WM_LBUTTONDBLCLK => self.act(Action::FullScreen),
            WM_CLOSED => self.closed = true,
            WM_TIMER => self.info_timer(),
            WM_LOADED => self.receive(),
            WM_RESIZED => {
                let _ = self.gpu.resize(client_size(self.hwnd));
                self.moved();
                self.render();
            }
            WM_DISPLAY => self.display_changed(),
            WM_REDRAW => self.render(),
            _ => return false,
        }
        true
    }

    fn act(&mut self, action: Action) {
        let center = {
            let (w, h) = client_size(self.hwnd);
            (w as f32 / 2.0, h as f32 / 2.0)
        };
        match action {
            Action::Close => self.closed = true,
            Action::Escape => {
                if self.screen == Screen::FullSwitched {
                    self.set_full_screen(false);
                } else {
                    self.closed = true;
                }
            }
            Action::FullScreen => {
                self.set_full_screen(!self.full_screen());
            }
            Action::Previous => self.go(self.index.checked_sub(1)),
            Action::Next => self.go(Some(self.index + 1)),
            Action::First => self.go(Some(0)),
            Action::Last => self.go(self.files.len().checked_sub(1)),
            Action::ZoomIn => self.zoom(ZOOM_STEP, center),
            Action::ZoomOut => self.zoom(1.0 / ZOOM_STEP, center),
            Action::Fit => {
                self.camera = Camera::default();
                self.render();
            }
            Action::Actual => {
                if let Some(image) = self.image() {
                    let size = image.size;
                    self.camera.actual_at(center, size, client_size(self.hwnd));
                    self.render();
                }
            }
            Action::RollOff => {
                self.roll_off = !self.roll_off;
                self.flash_info();
                self.render();
            }
            Action::Info => {
                self.pinned_info = !self.pinned_info;
                self.render();
            }
        }
    }

    fn zoom(&mut self, factor: f32, at: (f32, f32)) {
        if let Some(image) = self.image() {
            let size = image.size;
            self.camera
                .zoom_at(factor, at, size, client_size(self.hwnd));
            self.render();
        }
    }

    fn drag(&mut self, point: (i32, i32)) {
        let Some((start, moved)) = self.press else {
            return;
        };
        let far = (point.0 - start.0).abs() > CLICK_SLOP || (point.1 - start.1).abs() > CLICK_SLOP;
        if !moved && !far {
            return;
        }
        let delta = (
            (point.0 - self.pointer.0) as f32,
            (point.1 - self.pointer.1) as f32,
        );
        self.pointer = point;
        self.press = Some((start, true));
        if let Some(image) = self.image()
            && self.camera.zoom.is_some()
        {
            let size = image.size;
            self.camera.pan(delta, size, client_size(self.hwnd));
            self.render();
        }
    }

    fn release(&mut self) {
        self.press = None;
        // SAFETY: ends the capture started on the press.
        let _ = unsafe { ReleaseCapture() };
    }

    /// Switches between full screen on the window's screen and the
    /// window as it was.
    fn set_full_screen(&mut self, on: bool) {
        if on == self.full_screen() {
            return;
        }
        // SAFETY: changes this window's style and place.
        unsafe {
            if on {
                // Maximized windows come back as they were placed before.
                if IsZoomed(self.hwnd).as_bool() {
                    let _ = ShowWindow(self.hwnd, SW_RESTORE);
                }
                let _ = GetWindowRect(self.hwnd, &raw mut self.windowed);
            }
            let rect = if on {
                monitor_rects(self.monitor).map_or(self.windowed, |(screen, _)| screen)
            } else {
                self.windowed
            };
            SetWindowLongPtrW(self.hwnd, GWL_STYLE, (style(on) | WS_VISIBLE).0 as isize);
            // Switched on here, Escape leaves it rather than closing.
            self.screen = if on {
                Screen::FullSwitched
            } else {
                Screen::Window
            };
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOP),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            );
        }
    }

    /// The window moved, maybe to another screen: its HDR state and
    /// brightness are read again if so.
    fn moved(&mut self) {
        // SAFETY: a plain query.
        let monitor = unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) };
        if monitor != self.monitor {
            self.monitor = monitor;
            self.display_changed();
        }
    }

    /// Shows image `index`, if there is one.
    fn go(&mut self, index: Option<usize>) {
        let Some(index) = index.filter(|&i| i < self.files.len() && i != self.index) else {
            return;
        };
        self.index = index;
        self.camera = Camera::default();
        self.request();
        self.render();
    }

    /// Asks the loader for the image shown and its neighbours, and shows
    /// the image if it is ready.
    fn request(&mut self) {
        let mut indices = super::neighbours(self.index, self.files.len());
        let dropped: Vec<usize> = self
            .loaded
            .keys()
            .copied()
            .filter(|i| !indices.contains(i))
            .collect();
        self.loaded.retain(|i, _| indices.contains(i));
        self.dropped.extend(dropped);
        indices.retain(|i| !self.loaded.contains_key(i));
        let _ = self.wanted.send(Wanted {
            generation: self.generation,
            display: self.display,
            indices,
            dropped: std::mem::take(&mut self.dropped),
        });
        self.set_title();
        self.flash_info();
    }

    fn set_title(&self) {
        let name = self.files[self.index]
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        // SAFETY: sets this window's title.
        let _ = unsafe { SetWindowTextW(self.hwnd, &HSTRING::from(format!("{name} - hdrshot"))) };
    }

    /// The image shown, once it is on the GPU.
    fn image(&self) -> Option<&Loaded> {
        self.loaded.get(&self.index).and_then(|l| l.as_ref().ok())
    }

    /// Why the image shown can't be shown, if it can't.
    fn error(&self) -> Option<&String> {
        self.loaded.get(&self.index).and_then(|l| l.as_ref().err())
    }

    /// Takes in what the loader made and puts it on the GPU.
    fn receive(&mut self) {
        let mut current = false;
        while let Ok(prepared) = self.done.try_recv() {
            if prepared.generation != self.generation {
                continue;
            }
            // One the viewer has stepped away from meanwhile is let go.
            if prepared.index.abs_diff(self.index) > 1 {
                self.dropped.push(prepared.index);
                continue;
            }
            let loaded = prepared.result.and_then(|pixels| self.upload(pixels));
            current |= prepared.index == self.index;
            self.loaded.insert(prepared.index, loaded);
        }
        if current {
            self.render();
        }
    }

    fn upload(&self, pixels: Pixels) -> Result<Loaded, String> {
        let view = self
            .gpu
            .texture(
                (pixels.width, pixels.height),
                DXGI_FORMAT_R16G16B16A16_FLOAT,
                (pixels.rgba.as_ptr().cast(), 8),
                true,
            )
            .map_err(|e| e.message())?;
        Ok(Loaded {
            view,
            size: (pixels.width, pixels.height),
            look: pixels.look,
            took: pixels.took,
        })
    }

    /// HDR switched on or off, or the display's brightness changed:
    /// images are made again for the new state.
    fn display_changed(&mut self) {
        let display = display_of(self.monitor);
        // A new resolution: the window covers the screen again.
        if self.full_screen()
            && let Some((r, _)) = monitor_rects(self.monitor)
        {
            // SAFETY: moves this window; WM_SIZE resizes the buffers.
            let _ = unsafe {
                SetWindowPos(
                    self.hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
        }
        if display.hdr != self.display.hdr {
            // Everything is made again, for the new state.
            self.generation += 1;
            self.loaded.clear();
            self.dropped.clear();
        }
        self.display = display;
        self.request();
        self.render();
    }

    /// Shows the info line for a moment.
    fn flash_info(&mut self) {
        self.info_until = Some(Instant::now() + INFO_TIME);
        // SAFETY: a timer on this window, killed when it fires.
        unsafe {
            SetTimer(
                Some(self.hwnd),
                INFO_TIMER,
                INFO_TIME.as_millis() as u32,
                None,
            )
        };
    }

    fn info_timer(&mut self) {
        // SAFETY: the timer set in `flash_info`.
        let _ = unsafe { KillTimer(Some(self.hwnd), INFO_TIMER) };
        if self
            .info_until
            .is_some_and(|t| Instant::now() + Duration::from_millis(50) >= t)
        {
            self.info_until = None;
            self.render();
        }
    }

    fn info_visible(&self) -> bool {
        self.pinned_info
            || self.image().is_none()
            || self.info_until.is_some_and(|t| Instant::now() < t)
    }

    /// The info line's two lines.
    fn info_lines(&self, screen: (u32, u32)) -> (String, String) {
        let path = &self.files[self.index];
        let place = (self.index, self.files.len());
        if let Some(error) = self.error() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            return (
                format!("Can't show {name}: {error}"),
                super::HINT.to_owned(),
            );
        }
        let Some(image) = self.image() else {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            return (format!("Loading {name}…"), super::HINT.to_owned());
        };
        let zoom = self.camera.scale(image.size, screen);
        let shown = Shown {
            width: image.size.0,
            height: image.size.1,
            hdr: image.look.hdr,
            peak_nits: image.look.max * image.look.scale(&self.display) * SCRGB_WHITE_NITS,
        };
        let line = super::info_line(
            path,
            place,
            Some(&shown),
            &self.display,
            self.roll_off,
            zoom,
        );
        let line = format!("{line}  ·  decoded in {:.2} s", image.took.as_secs_f32());
        (line, super::HINT.to_owned())
    }

    /// Draws the frame and shows it.
    fn render(&mut self) {
        let screen = client_size(self.hwnd);
        self.gpu.begin(screen);
        if let Some(image) = self.image() {
            let rect = self.camera.rect(image.size, screen);
            let scale = image.look.scale(&self.display);
            let tone = Tone::new(scale, image.look.max * scale, &self.display, self.roll_off);
            let params = Params {
                dest: clip_rect(rect, screen),
                tone: [tone.scale, tone.knee, tone.source_peak, tone.target_peak],
                text: [0.0; 4],
            };
            // Pixel for pixel or closer: sharp pixels, not blurred.
            let sampler = if self.camera.scale(image.size, screen) >= 2.0 {
                &self.gpu.sharp
            } else {
                &self.gpu.smooth
            };
            self.gpu
                .draw(&self.gpu.image_shader, &image.view, sampler, &params, false);
        }
        if self.info_visible() {
            self.draw_info(screen);
        }
        if !self.gpu.present() {
            self.recover();
        }
    }

    /// Makes the GPU objects again after the GPU was reset, and the images
    /// with them. Closes the viewer if that fails twice in a row.
    fn recover(&mut self) {
        self.lost += 1;
        let gpu = (self.lost <= 2)
            .then(|| Gpu::new(self.hwnd, client_size(self.hwnd)).ok())
            .flatten();
        let Some(gpu) = gpu else {
            self.closed = true;
            return;
        };
        self.gpu = gpu;
        self.strip = None;
        self.generation += 1;
        self.loaded.clear();
        self.dropped.clear();
        self.request();
        // SAFETY: posts to this window; drawn by the loop.
        let _ = unsafe { PostMessageW(Some(self.hwnd), WM_REDRAW, WPARAM(0), LPARAM(0)) };
    }

    fn draw_info(&mut self, screen: (u32, u32)) {
        let (line, hint) = self.info_lines(screen);
        let text = format!("{line}\n{hint}");
        let stale = self
            .strip
            .as_ref()
            .is_none_or(|(_, size, t)| *t != text || size.0 != screen.0);
        if stale {
            // SAFETY: reads this window's scale.
            let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96);
            self.strip = text_strip(&[&line, &hint], screen.0, dpi).and_then(|(pixels, height)| {
                let view = self
                    .gpu
                    .texture(
                        (screen.0, height),
                        DXGI_FORMAT_B8G8R8A8_UNORM,
                        (pixels.as_ptr().cast(), 4),
                        false,
                    )
                    .ok()?;
                Some((view, (screen.0, height), text))
            });
        }
        let Some((view, size, _)) = &self.strip else {
            return;
        };
        let bottom = screen.1 as f32;
        let rect = [0.0, bottom - size.1 as f32, screen.0 as f32, bottom];
        // White text at SDR white, as Windows shows white in apps.
        let white = if self.display.hdr {
            self.display.sdr_white
        } else {
            1.0
        };
        let params = Params {
            dest: clip_rect(rect, screen),
            tone: [1.0, f32::MAX, 1.0, 1.0],
            text: [white, 0.55, 0.0, 0.0],
        };
        self.gpu
            .draw(&self.gpu.text_shader, view, &self.gpu.sharp, &params, true);
    }
}

/// `rect` in screen pixels as clip space: left, top, right, bottom.
fn clip_rect(rect: [f32; 4], screen: (u32, u32)) -> [f32; 4] {
    let (w, h) = (screen.0.max(1) as f32, screen.1.max(1) as f32);
    [
        rect[0] / w * 2.0 - 1.0,
        1.0 - rect[1] / h * 2.0,
        rect[2] / w * 2.0 - 1.0,
        1.0 - rect[3] / h * 2.0,
    ]
}

fn client_size(hwnd: HWND) -> (u32, u32) {
    let mut rect = RECT::default();
    // SAFETY: reads this window's size.
    let _ = unsafe { GetClientRect(hwnd, &raw mut rect) };
    (
        (rect.right - rect.left).max(1) as u32,
        (rect.bottom - rect.top).max(1) as u32,
    )
}
