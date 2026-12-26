//! The viewer's window on Windows: a borderless window covering one
//! screen, drawn with Direct3D 11 into a half-float swap chain in the
//! scRGB colour space, which Windows composes HDR in.
//!
//! Input is read from the thread's message queue in [`show`]'s loop, so
//! the window procedure keeps no state. Images are decoded on a thread of
//! their own, the next and previous ones ahead of time.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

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
    CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC,
    DeleteObject, DrawTextW, FW_NORMAL, GetMonitorInfoW, GetStockObject, HDC, HMONITOR,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow, NULL_PEN,
    OUT_DEFAULT_PRECIS, RoundRect, ScreenToClient, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT, ValidateRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWL_STYLE,
    GetClientRect, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowLongPtrW,
    GetWindowRect, HTCLIENT, HWND_TOP, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_SIZEALL, IDC_SIZENESW,
    IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, IsZoomed, KillTimer, LoadCursorW, LoadIconW, MSG,
    PostMessageW, PostQuitMessage, RegisterClassExW, SW_RESTORE, SW_SHOW, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SetCursor, SetForegroundWindow, SetTimer,
    SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, WINDOW_STYLE, WM_APP,
    WM_CAPTURECHANGED, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ERASEBKGND, WM_EXITSIZEMOVE,
    WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_MOVE, WM_PAINT, WM_QUIT, WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR,
    WM_SIZE, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSEXW, WS_EX_APPWINDOW, WS_OVERLAPPEDWINDOW, WS_POPUP,
    WS_VISIBLE,
};
use windows::core::{BOOL, HSTRING, Interface, PCSTR, PCWSTR, s, w};

use super::crop::{Button, Cropping, Layout, Outcome, Placed, Pointing};
use super::load::{Images, Pixels};
use super::{Action, Camera, Cropped, Display, Tone, ViewOptions, Viewed, ZOOM_STEP};
use crate::crop_frame::{Area, Grip};
use hdrshot_core::color::SCRGB_WHITE_NITS;

/// Posted to the window: an image was decoded.
const WM_LOADED: u32 = WM_APP + 1;
/// Posted by the window procedure: redraw, close, the size or the
/// display changed.
const WM_REDRAW: u32 = WM_APP + 2;
const WM_CLOSED: u32 = WM_APP + 3;
const WM_RESIZED: u32 = WM_APP + 4;
const WM_DISPLAY: u32 = WM_APP + 5;
/// Posted by the window procedure: another window took the mouse, so a
/// drag in progress ends.
const WM_LOST: u32 = WM_APP + 6;
/// Sent once the pointer leaves the window, after `TrackMouseEvent`.
const WM_MOUSELEAVE: u32 = 0x02a3;

/// The timer that hides the info line.
const INFO_TIMER: usize = 1;
/// How long the info line shows after opening or stepping to an image.
const INFO_TIME: Duration = Duration::from_millis(2500);
/// A drag shorter than this, in pixels, is a click.
const CLICK_SLOP: i32 = 5;
/// SDR white when Windows doesn't say, in scRGB: 200 nits.
const DEFAULT_SDR_WHITE: f32 = 2.5;
/// Peak when the display doesn't say, in scRGB: 1,000 nits.
const DEFAULT_PEAK: f32 = 12.5;

/// Whether a viewer is open in this process: they share the GPU objects
/// (see [`Shared`]), whose drawing context serves one thread at a time.
static OPEN: AtomicBool = AtomicBool::new(false);

/// See [`super::show`].
pub fn show(files: Vec<PathBuf>, start: usize, options: &ViewOptions) -> Result<Viewed, String> {
    /// Clears [`OPEN`] when the viewer ends, even by a panic.
    struct Closed;
    impl Drop for Closed {
        fn drop(&mut self) {
            OPEN.store(false, Ordering::Release);
        }
    }
    if OPEN.swap(true, Ordering::AcqRel) {
        return Err("The HDR viewer is already open".to_owned());
    }
    let _closed = Closed;
    show_dpi_aware(files, start, options)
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
                index: viewer.images.index,
                full_screen: viewer.full_screen(),
                cropped: viewer.cropped,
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
        // The loop sets the cursor as the pointer moves over the picture.
        WM_SETCURSOR if (lparam.0 & 0xffff) as u32 == HTCLIENT => LRESULT(1),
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
        WM_CAPTURECHANGED if lparam.0 != hwnd.0 as isize => post(WM_LOST),
        // SAFETY: the default handling, as for any message.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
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
    overlay_shader: ID3D11PixelShader,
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
    float4 frame; // the crop frame on the screen, in pixels
    float4 shown; // the picture on the screen, in pixels
    float4 style; // brightness of white lines, pixels per point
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
bool inside(float2 p, float4 r) { return p.x >= r.x && p.x <= r.z && p.y >= r.y && p.y <= r.w; }
// The crop frame over the picture: the parts cut away dimmed, the
// frame's edge, thirds and corner handles in white.
float4 overlay(V v) : SV_Target {
    float2 p = v.pos.xy;
    float u = style.y;
    float4 f = frame;
    float2 size = f.zw - f.xy;
    float line_ = 0;
    // The edge, 1.5 points wide, centred on it.
    float h = 0.75 * u;
    if (inside(p, f + float4(-h, -h, h, h)) && !inside(p, f + float4(h, h, -h, -h))) line_ = 1;
    // Thirds.
    if (inside(p, f) && min(size.x, size.y) > 24 * u) {
        float2 t1 = f.xy + size / 3, t2 = f.xy + size * 2 / 3;
        float d = min(min(abs(p.x - t1.x), abs(p.x - t2.x)), min(abs(p.y - t1.y), abs(p.y - t2.y)));
        if (d <= 0.5 * u) line_ = max(line_, 0.3);
    }
    // Corner handles: two arms 4 points thick from each corner, inward.
    float arm = min(14 * u, min(size.x, size.y) / 2);
    float t = 2 * u;
    for (int i = 0; i < 4; i++) {
        float2 c = float2(i & 1 ? f.z : f.x, i & 2 ? f.w : f.y);
        float2 s = float2(i & 1 ? -1 : 1, i & 2 ? -1 : 1);
        float2 q = (p - c) * s;
        if ((q.x >= -t && q.x <= arm && abs(q.y) <= t) || (q.y >= -t && q.y <= arm && abs(q.x) <= t)) line_ = 1;
    }
    if (line_ > 0) return float4(style.xxx * line_, line_);
    if (inside(p, shown) && !inside(p, f)) return float4(0, 0, 0, 0.6);
    return float4(0, 0, 0, 0);
}
";

/// The constant buffer, as `Params` above.
#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    dest: [f32; 4],
    tone: [f32; 4],
    text: [f32; 4],
    frame: [f32; 4],
    shown: [f32; 4],
    style: [f32; 4],
}

impl Params {
    /// Only where to draw, with the rest left alone: no tone, text or
    /// frame.
    const fn at(dest: [f32; 4]) -> Self {
        Self {
            dest,
            tone: [1.0, f32::MAX, 1.0, 1.0],
            text: [0.0; 4],
            frame: [0.0; 4],
            shown: [0.0; 4],
            style: [0.0; 4],
        }
    }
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
    overlay_shader: ID3D11PixelShader,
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
        let ps_overlay = compile(s!("overlay"), s!("ps_4_0"))?;
        let (mut vertex, mut image_shader, mut text_shader) = (None, None, None);
        let mut overlay_shader = None;
        let mut params = None;
        // SAFETY: valid bytecode, descriptions and out pointers.
        unsafe {
            device.CreateVertexShader(&vs, None, Some(&raw mut vertex))?;
            device.CreatePixelShader(&ps_image, None, Some(&raw mut image_shader))?;
            device.CreatePixelShader(&ps_text, None, Some(&raw mut text_shader))?;
            device.CreatePixelShader(&ps_overlay, None, Some(&raw mut overlay_shader))?;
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
            overlay_shader: overlay_shader.ok_or_else(none)?,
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
            overlay_shader,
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
            overlay_shader,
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

    /// Draws the rectangle `params.dest` with `shader`, which samples
    /// nothing.
    fn draw_plain(&self, shader: &ID3D11PixelShader, params: &Params, blend: bool) {
        // SAFETY: as in `draw`.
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
    let pixels = gdi_strip((width, height), dpi, |dc| {
        let top = 6 * dpi / 96;
        for (i, line) in lines.iter().enumerate() {
            let y = (top + line_height * i as u32) as i32;
            let rect = RECT {
                left: 16,
                top: y,
                right: width as i32 - 16,
                bottom: y + line_height as i32,
            };
            draw_text(dc, line, rect);
        }
    })?;
    Some((pixels, height))
}

/// The crop bar drawn by GDI, `size` large: its line of text and its
/// buttons, each `(button, where, (pressed or chosen, under the pointer))`,
/// in white and greys, as the text shader takes them. `top` is where the
/// bar starts in the window, which the layout is measured from.
fn crop_bar(
    text: &str,
    text_area: Area,
    buttons: &[(Button, Area, (bool, bool))],
    (size, top): ((u32, u32), f32),
    dpi: u32,
) -> Option<Vec<u8>> {
    let rect = |a: Area| RECT {
        left: a.left.round() as i32,
        top: (a.top - top).round() as i32,
        right: a.right.round() as i32,
        bottom: (a.bottom - top).round() as i32,
    };
    gdi_strip(size, dpi, |dc| {
        draw_text(dc, text, rect(text_area));
        let radius = (8 * dpi / 96) as i32;
        for &(button, area, (on, hover)) in buttons {
            // Grey levels: the text shader shows them as white this bright.
            let level: u32 = match (button, on, hover) {
                (_, true, _) => 0x80,
                (Button::Save, false, true) => 0x78,
                (Button::Save, false, false) => 0x58,
                (_, false, true) => 0x48,
                (_, false, false) => 0x26,
            };
            let r = rect(area);
            // SAFETY: a brush made, selected, and freed here, on `dc`.
            unsafe {
                let brush = CreateSolidBrush(windows::Win32::Foundation::COLORREF(
                    level | (level << 8) | (level << 16),
                ));
                let old_brush = SelectObject(dc, brush.into());
                let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
                let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
                SelectObject(dc, old_pen);
                SelectObject(dc, old_brush);
                let _ = DeleteObject(brush.into());
            }
            draw_text(dc, button.label(), r);
        }
    })
}

/// Draws `text` in white, centred in `rect`, ending in an ellipsis if it
/// doesn't fit, on a DC set up by [`gdi_strip`].
fn draw_text(dc: HDC, text: &str, mut rect: RECT) {
    let mut text: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: draws on a live DC within `rect`.
    unsafe {
        DrawTextW(
            dc,
            &mut text,
            &raw mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }
}

/// A black BGRA bitmap `size` large that `draw` draws on with GDI, in
/// white Segoe UI at the window's scale `dpi`; its pixels.
fn gdi_strip(size: (u32, u32), dpi: u32, draw: impl FnOnce(HDC)) -> Option<Vec<u8>> {
    let (width, height) = size;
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
        );
        let Ok(bitmap) = bitmap else {
            let _ = DeleteDC(dc);
            return None;
        };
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
        draw(dc);
        let len = (width * height * 4) as usize;
        let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec();
        SelectObject(dc, old_font);
        let _ = DeleteObject(font.into());
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        Some(pixels)
    }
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
    images: Images<ID3D11ShaderResourceView>,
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
    /// Cropping, when the viewer was opened to crop.
    crop: Option<Cropping>,
    /// The crop bar's texture, its size and what it shows.
    bar: Option<(ID3D11ShaderResourceView, (u32, u32), String)>,
    /// The part to keep, once Save is chosen.
    cropped: Option<Cropped>,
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
        let window = hwnd.0 as isize;
        let wake = move || {
            // SAFETY: posts to the viewer's window, if it is still there.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(window as *mut _)),
                    WM_LOADED,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        };
        let images = Images::new(files, index, display_of(monitor), options, wake);
        let gpu = Gpu::new(hwnd, client_size(hwnd))?;
        Ok(Self {
            hwnd,
            monitor,
            gpu,
            images,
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
            crop: options.crop.then(Cropping::default),
            bar: None,
            cropped: None,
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
        // A held Enter or Esc that closed the last crop view mustn't save
        // or close the next one.
        let repeat = msg.message == WM_KEYDOWN && msg.lParam.0 & (1 << 30) != 0;
        let enter_or_esc = [VK_RETURN, VK_ESCAPE].map(|k| usize::from(k.0));
        if self.crop.is_some() && repeat && enter_or_esc.contains(&msg.wParam.0) {
            return true;
        }
        if self.crop.is_some() && self.handle_crop(msg.message, msg.wParam.0, point) {
            return true;
        }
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
                let at = self.in_view((p.x as f32, p.y as f32));
                self.zoom(ZOOM_STEP.powf(notches), at);
            }
            WM_LBUTTONDOWN => {
                self.press = Some((point, false));
                self.pointer = point;
                // SAFETY: captures the mouse for this window while dragging.
                unsafe { SetCapture(self.hwnd) };
            }
            WM_MOUSEMOVE => {
                set_cursor(Pointing::Nothing);
                self.drag(point);
            }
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
            WM_LOST => {
                self.press = None;
                if let Some(crop) = &mut self.crop
                    && crop.busy()
                {
                    crop.lost();
                    self.render();
                }
            }
            WM_REDRAW => self.render(),
            _ => return false,
        }
        true
    }

    fn act(&mut self, action: Action) {
        let center = {
            let (w, h) = self.view_size();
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
            Action::Previous => self.go(self.images.index.checked_sub(1)),
            Action::Next => self.go(Some(self.images.index + 1)),
            Action::First => self.go(Some(0)),
            Action::Last => self.go(self.images.last()),
            Action::ZoomIn => self.zoom(ZOOM_STEP, center),
            Action::ZoomOut => self.zoom(1.0 / ZOOM_STEP, center),
            Action::Fit => {
                self.camera = Camera::default();
                self.render();
            }
            Action::Actual => {
                if let Some(size) = self.picture_size() {
                    self.camera.actual_at(center, size, self.view_size());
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
        if let Some(size) = self.picture_size() {
            self.camera.zoom_at(factor, at, size, self.view_size());
            self.render();
        }
    }

    /// The size the camera measures the picture in: the image's own when
    /// cropping, so the frame is in its pixels; else the texture's.
    fn picture_size(&self) -> Option<(u32, u32)> {
        let image = self.images.image()?;
        Some(if self.crop.is_some() {
            image.full
        } else {
            image.size
        })
    }

    /// Where the crop bar and the picture go, when cropping.
    fn layout(&self) -> Layout {
        // SAFETY: reads this window's scale.
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96);
        Layout::new(client_size(self.hwnd), dpi as f32 / 96.0)
    }

    /// The size of what the camera shows the picture in: the window, or
    /// above the crop bar when cropping.
    fn view_size(&self) -> (u32, u32) {
        if self.crop.is_some() {
            self.layout().room_size()
        } else {
            client_size(self.hwnd)
        }
    }

    /// `p`, in the window, as the camera takes it.
    fn in_view(&self, p: (f32, f32)) -> (f32, f32) {
        if self.crop.is_some() {
            self.layout().in_room(p)
        } else {
            p
        }
    }

    /// Where the picture is on the screen when cropping, once it is there.
    fn placed(&self, layout: &Layout) -> Option<Placed> {
        Some(layout.placed(&self.camera, self.picture_size()?))
    }

    /// Handles what the crop view does differently; whether it did.
    fn handle_crop(&mut self, message: u32, key: usize, point: (i32, i32)) -> bool {
        let layout = self.layout();
        let placed = self.placed(&layout);
        let size = self.picture_size().unwrap_or((1, 1));
        let p = (point.0 as f32, point.1 as f32);
        let Some(crop) = &mut self.crop else {
            return false;
        };
        let outcome = match message {
            WM_KEYDOWN => match key {
                // Enter saves and Esc cancels, also full screen; Space,
                // stepping and the info line do nothing.
                k if k == usize::from(VK_RETURN.0) => Outcome::Save,
                k if k == usize::from(VK_ESCAPE.0) => Outcome::Cancel,
                _ => match super::key_action(key as u16) {
                    Some(
                        Action::Close
                        | Action::Previous
                        | Action::Next
                        | Action::First
                        | Action::Last
                        | Action::Info,
                    ) => Outcome::None,
                    _ => return false,
                },
            },
            // The left button does nothing while the right one pans.
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP if self.press.is_some() => {
                Outcome::None
            }
            // A double-click is a press here: it doesn't switch full screen.
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                // SAFETY: captures the mouse for this window while dragging.
                unsafe { SetCapture(self.hwnd) };
                crop.press(p, &layout, placed.as_ref(), size)
            }
            WM_MOUSEMOVE if self.press.is_none() => {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: asks for WM_MOUSELEAVE, so a button's highlight
                // goes when the pointer leaves the window.
                let _ = unsafe { TrackMouseEvent(&raw mut track) };
                let outcome = crop.moved(p, &layout, placed.as_ref(), size);
                set_cursor(crop.pointing(p, &layout, placed.as_ref(), size));
                outcome
            }
            WM_LBUTTONUP => {
                // SAFETY: ends the capture started on the press.
                let _ = unsafe { ReleaseCapture() };
                crop.release(p, &layout, size)
            }
            WM_MOUSELEAVE if !crop.busy() => crop.moved((-1.0, -1.0), &layout, None, size),
            // The right button pans a zoomed picture, but not in the middle
            // of a drag of the frame.
            WM_RBUTTONDOWN | WM_RBUTTONDBLCLK if crop.busy() => Outcome::None,
            WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => {
                self.press = Some((point, false));
                self.pointer = point;
                // SAFETY: as above.
                unsafe { SetCapture(self.hwnd) };
                Outcome::None
            }
            // Only a pan started by the right button ends with it, so it
            // can't end a drag of the frame.
            WM_RBUTTONUP if self.press.is_some() => {
                self.release();
                Outcome::None
            }
            WM_RBUTTONUP => Outcome::None,
            _ => return false,
        };
        self.crop_outcome(outcome);
        true
    }

    /// Does what the crop view asked for.
    fn crop_outcome(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::None => {}
            Outcome::Redraw => self.render(),
            Outcome::Cancel => self.closed = true,
            Outcome::Save => {
                let frame = self.crop.as_ref().and_then(|c| c.frame);
                if let (Some(frame), Some(size)) = (frame, self.picture_size()) {
                    self.cropped = Some(Cropped { frame, size });
                    self.closed = true;
                }
            }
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
        if let Some(size) = self.picture_size()
            && self.camera.zoom.is_some()
        {
            self.camera.pan(delta, size, self.view_size());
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
        if self.images.go(index) {
            self.camera = Camera::default();
            self.request();
            self.render();
        }
    }

    /// Asks the loader for the image shown and its neighbours.
    fn request(&mut self) {
        self.images.request();
        self.set_title();
        self.flash_info();
    }

    fn set_title(&self) {
        let verb = if self.crop.is_some() { "Crop " } else { "" };
        let title = format!("{verb}{} - hdrshot", self.images.name());
        // SAFETY: sets this window's title.
        let _ = unsafe { SetWindowTextW(self.hwnd, &HSTRING::from(title)) };
    }

    /// Takes in what the loader made and puts it on the GPU.
    fn receive(&mut self) {
        let gpu = &self.gpu;
        let upload = |pixels: Pixels| {
            gpu.texture(
                (pixels.width, pixels.height),
                DXGI_FORMAT_R16G16B16A16_FLOAT,
                (pixels.rgba.as_ptr().cast(), 8),
                true,
            )
            .map_err(|e| e.message())
        };
        if self.images.receive(upload) {
            if let (Some(crop), Some(image)) = (&mut self.crop, self.images.image()) {
                crop.start(image.full);
            }
            self.render();
        }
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
        self.images.set_display(display);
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
            || self.images.image().is_none()
            || self.info_until.is_some_and(|t| Instant::now() < t)
    }

    /// Draws the frame and shows it.
    fn render(&mut self) {
        let screen = client_size(self.hwnd);
        self.gpu.begin(screen);
        if self.crop.is_some() {
            self.render_crop(screen);
        } else if let Some(image) = self.images.image() {
            let rect = self.camera.rect(image.size, screen);
            let scale = image.look.scale(&self.images.display);
            let tone = Tone::new(
                scale,
                image.look.max * scale,
                &self.images.display,
                self.roll_off,
            );
            let params = Params {
                tone: [tone.scale, tone.knee, tone.source_peak, tone.target_peak],
                ..Params::at(clip_rect(rect, screen))
            };
            // Pixel for pixel or closer: sharp pixels, not blurred.
            let sampler = if self.camera.scale(image.size, screen) >= 2.0 {
                &self.gpu.sharp
            } else {
                &self.gpu.smooth
            };
            self.gpu.draw(
                &self.gpu.image_shader,
                &image.texture,
                sampler,
                &params,
                false,
            );
        }
        // The crop view has its own line of text, in its bar.
        if self.crop.is_none() && self.info_visible() {
            self.draw_info(screen);
        }
        if self.gpu.present() {
            self.lost = 0;
        } else {
            self.recover();
        }
    }

    /// Draws the crop view: the picture above the bar, the frame over it,
    /// and the bar.
    fn render_crop(&mut self, screen: (u32, u32)) {
        let layout = self.layout();
        if let (Some(image), Some(placed)) = (self.images.image(), self.placed(&layout)) {
            let scale = image.look.scale(&self.images.display);
            let tone = Tone::new(
                scale,
                image.look.max * scale,
                &self.images.display,
                self.roll_off,
            );
            let shown = placed.shown;
            let rect = [shown.left, shown.top, shown.right, shown.bottom];
            let params = Params {
                tone: [tone.scale, tone.knee, tone.source_peak, tone.target_peak],
                ..Params::at(clip_rect(rect, screen))
            };
            let on_screen = image.size.0 as f32 / (shown.right - shown.left).max(1.0);
            let sampler = if on_screen <= 0.5 {
                &self.gpu.sharp
            } else {
                &self.gpu.smooth
            };
            self.gpu.draw(
                &self.gpu.image_shader,
                &image.texture,
                sampler,
                &params,
                false,
            );
            if let Some(frame) = self.crop.as_ref().and_then(|c| c.frame) {
                let f = placed.to_screen(frame);
                let whole = [0.0, 0.0, screen.0 as f32, screen.1 as f32];
                let params = Params {
                    frame: [f.left, f.top, f.right, f.bottom],
                    shown: rect,
                    style: [self.white(), layout.unit, 0.0, 0.0],
                    ..Params::at(clip_rect(whole, screen))
                };
                self.gpu.draw_plain(&self.gpu.overlay_shader, &params, true);
            }
        }
        self.draw_bar(&layout, screen);
    }

    /// White for lines and text: at SDR white, as Windows shows white in
    /// apps.
    fn white(&self) -> f32 {
        if self.images.display.hdr {
            self.images.display.sdr_white
        } else {
            1.0
        }
    }

    /// The crop bar along the bottom.
    fn draw_bar(&mut self, layout: &Layout, screen: (u32, u32)) {
        let Some(crop) = &self.crop else { return };
        let error = self.images.error().cloned();
        let text = crop.text(&self.images.name(), error.as_deref());
        let buttons: Vec<(Button, Area, (bool, bool))> = layout
            .buttons
            .iter()
            .map(|&(button, area)| (button, area, crop.looks(button)))
            .collect();
        let size = (screen.0, layout.bar.height().max(1.0) as u32);
        let key = format!("{text}|{buttons:?}|{size:?}");
        if self.bar.as_ref().is_none_or(|(_, _, k)| *k != key) {
            // SAFETY: reads this window's scale.
            let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96);
            self.bar = crop_bar(&text, layout.text, &buttons, (size, layout.bar.top), dpi)
                .and_then(|pixels| {
                    let view = self
                        .gpu
                        .texture(
                            size,
                            DXGI_FORMAT_B8G8R8A8_UNORM,
                            (pixels.as_ptr().cast(), 4),
                            false,
                        )
                        .ok()?;
                    Some((view, size, key))
                });
        }
        let Some((view, size, _)) = &self.bar else {
            return;
        };
        let rect = [
            0.0,
            layout.bar.top,
            size.0 as f32,
            layout.bar.top + size.1 as f32,
        ];
        let params = Params {
            // Opaque, so a zoomed picture doesn't show behind the buttons.
            text: [self.white(), 1.0, 0.0, 0.0],
            ..Params::at(clip_rect(rect, screen))
        };
        self.gpu
            .draw(&self.gpu.text_shader, view, &self.gpu.sharp, &params, true);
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
        self.bar = None;
        self.images.reset();
        self.request();
        // SAFETY: posts to this window; drawn by the loop.
        let _ = unsafe { PostMessageW(Some(self.hwnd), WM_REDRAW, WPARAM(0), LPARAM(0)) };
    }

    fn draw_info(&mut self, screen: (u32, u32)) {
        let (line, hint) = self.images.info_lines(screen, &self.camera, self.roll_off);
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
        let white = if self.images.display.hdr {
            self.images.display.sdr_white
        } else {
            1.0
        };
        let params = Params {
            text: [white, 0.55, 0.0, 0.0],
            ..Params::at(clip_rect(rect, screen))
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

/// Shows the cursor for what the pointer points at.
fn set_cursor(pointing: Pointing) {
    let cursor = match pointing {
        Pointing::Nothing => IDC_ARROW,
        Pointing::Button => IDC_HAND,
        Pointing::Frame(grip) => match grip {
            Grip::Move => IDC_SIZEALL,
            Grip::New => IDC_CROSS,
            Grip::Corner { right, bottom } if right == bottom => IDC_SIZENWSE,
            Grip::Corner { .. } => IDC_SIZENESW,
            Grip::Left | Grip::Right => IDC_SIZEWE,
            Grip::Top | Grip::Bottom => IDC_SIZENS,
        },
    };
    // SAFETY: a system cursor, shared, never freed.
    unsafe {
        if let Ok(cursor) = LoadCursorW(None, cursor) {
            SetCursor(Some(cursor));
        }
    }
}
