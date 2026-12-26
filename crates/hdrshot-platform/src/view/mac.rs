//! The viewer's window on macOS: an AppKit window whose view is a Metal
//! layer of half floats in extended linear sRGB with extended dynamic
//! range (EDR) on, so values above 1.0, SDR white, show brighter on an
//! HDR or XDR display, up to its headroom.
//!
//! AppKit windows live on the main thread, in the app's event loop: the
//! viewer is kept there in a thread-local and reached from the view's
//! event methods. Whatever AppKit may answer with a call back into the
//! viewer (closing, full screen) is done after the viewer is let go of,
//! from the main queue.

use std::cell::RefCell;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSColor, NSCursor, NSEvent,
    NSEventModifierFlags, NSEventType, NSResponder, NSScreen, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowDelegate, NSWindowStyleMask,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGColorSpace, kCGColorSpaceExtendedLinearSRGB};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSPoint, NSString};
use objc2_metal::{
    MTLBlendFactor, MTLBlitCommandEncoder, MTLClearColor, MTLCommandBuffer, MTLCommandEncoder,
    MTLCommandQueue, MTLCreateSystemDefaultDevice, MTLDevice, MTLLibrary, MTLLoadAction, MTLOrigin,
    MTLPixelFormat, MTLPrimitiveType, MTLRegion, MTLRenderCommandEncoder, MTLRenderPassDescriptor,
    MTLRenderPipelineDescriptor, MTLRenderPipelineState, MTLSamplerAddressMode,
    MTLSamplerDescriptor, MTLSamplerMinMagFilter, MTLSamplerMipFilter, MTLSamplerState, MTLSize,
    MTLStoreAction, MTLTexture, MTLTextureDescriptor,
};
use objc2_quartz_core::{
    CALayer, CAMetalDrawable, CAMetalLayer, CATextLayer, CATransaction, kCAAlignmentCenter,
    kCATruncationEnd,
};

use super::crop::{Button, Cropping, Layout, Outcome, Placed, Pointing};
use super::load::{Images, Pixels};
use super::{Action, Camera, Cropped, Display, Tone, ViewOptions, Viewed, ZOOM_STEP};
use crate::crop_frame::{Area, Grip};

/// SDR white in scRGB: 1.0 in the layer, taken as 100 nits as macOS does
/// for HDR video, so HDR images show their nits relative to it.
const EDR_WHITE: f32 = 100.0 / 80.0;
/// The least headroom above SDR white that counts as an HDR display; with
/// less, highlights would be cut so soon that the SDR picture is better.
const MIN_HEADROOM: f64 = 1.5;
/// How long the info line shows after opening or stepping to an image.
const INFO_TIME: Duration = Duration::from_millis(2500);
/// The info line's height and text size, in points.
const STRIP_HEIGHT: f64 = 46.0;
const TEXT_SIZE: f64 = 13.0;

/// Called with how the viewer was left once it closes.
type Closed = Box<dyn FnOnce(Result<Viewed, String>) + Send>;

thread_local! {
    /// The viewer while it is open, on the main thread.
    static VIEWER: RefCell<Option<Viewer>> = const { RefCell::new(None) };
}

/// Runs `f` on the viewer, if it is open and not busy (in a call that
/// led AppKit to call back).
fn with<R>(f: impl FnOnce(&mut Viewer) -> R) -> Option<R> {
    VIEWER.with(|cell| {
        let mut viewer = cell.try_borrow_mut().ok()?;
        viewer.as_mut().map(f)
    })
}

/// Runs `f` on the viewer soon, from the main queue, outside of whatever
/// runs now.
fn later(f: impl FnOnce(&mut Viewer) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        with(f);
    });
}

/// See [`super::show`]: opens the viewer and runs the app's event loop
/// until it closes.
pub fn show(files: Vec<PathBuf>, start: usize, options: &ViewOptions) -> Result<Viewed, String> {
    let mtm = MainThreadMarker::new()
        .ok_or_else(|| "The HDR viewer must be opened on the main thread".to_owned())?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let result = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&result);
    open(
        files,
        start,
        *options,
        Box::new(move |r| {
            *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(r);
            if let Some(mtm) = MainThreadMarker::new() {
                stop(&NSApplication::sharedApplication(mtm));
            }
        }),
    );
    // Opening may have failed at once, before the loop.
    let early = result.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(early) = early {
        return early;
    }
    #[expect(deprecated, reason = "activate() needs macOS 14")]
    app.activateIgnoringOtherApps(true);
    app.run();
    result
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
        .unwrap_or_else(|| Err("The HDR viewer stopped unexpectedly".to_owned()))
}

/// Ends `app.run()`: it returns after the next event, so one is sent.
fn stop(app: &NSApplication) {
    app.stop(None);
    let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined,
        NSPoint::new(0.0, 0.0),
        NSEventModifierFlags::empty(),
        0.0,
        0,
        None,
        0,
        0,
        0,
    );
    if let Some(event) = event {
        app.postEvent_atStart(&event, true);
    }
}

/// See [`super::open`].
pub fn open(files: Vec<PathBuf>, start: usize, options: ViewOptions, closed: Closed) {
    let Some(mtm) = MainThreadMarker::new() else {
        closed(Err(
            "The HDR viewer must be opened on the main thread".to_owned()
        ));
        return;
    };
    let busy = VIEWER.with(|cell| cell.try_borrow().map_or(true, |v| v.is_some()));
    if busy {
        closed(Err("The HDR viewer is already open".to_owned()));
        return;
    }
    match Viewer::new(mtm, files, start, options) {
        Ok(mut viewer) => {
            viewer.closed = Some(closed);
            let window = viewer.window.clone();
            let full_screen = options.full_screen;
            viewer.request();
            VIEWER.with(|cell| *cell.borrow_mut() = Some(viewer));
            window.makeKeyAndOrderFront(None);
            if full_screen {
                // Queued, so it runs once the app is running and active:
                // AppKit can drop it before then.
                toggle_full_screen();
            }
            with(Viewer::render);
        }
        Err(e) => closed(Err(format!("Couldn't open the HDR viewer: {e}"))),
    }
}

/// See [`super::warm_up`].
pub fn warm_up() {
    let _ = shared();
}

/// The GPU objects every viewer shares, made once: the device and the
/// compiled shaders.
struct Shared {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pipeline: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    /// The crop frame over the picture, blended onto it.
    overlay: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    /// Linear filtering with mipmaps, and nearest for close-ups.
    smooth: Retained<ProtocolObject<dyn MTLSamplerState>>,
    sharp: Retained<ProtocolObject<dyn MTLSamplerState>>,
}

static SHARED: Mutex<Option<Arc<Shared>>> = Mutex::new(None);

fn shared() -> Result<Arc<Shared>, String> {
    let mut slot = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(shared) = &*slot {
        return Ok(Arc::clone(shared));
    }
    let shared = Arc::new(Shared::new()?);
    *slot = Some(Arc::clone(&shared));
    Ok(shared)
}

/// The shader: the image placed at `dest`, scaled and rolled off as
/// [`Tone`] says, then brought to the layer's units by `out`.
const SHADER: &str = r"
#include <metal_stdlib>
using namespace metal;
struct Params {
    float4 dest;  // left, top, right, bottom in clip space
    float4 tone;  // scale, knee, source peak, target peak
    float4 out;   // multiplier into the layer's units
    float4 frame; // the crop frame on the screen, in pixels
    float4 shown; // the picture on the screen, in pixels
    float4 style; // brightness of white lines, pixels per point
};
struct V { float4 pos [[position]]; float2 uv; };
vertex V vs(uint id [[vertex_id]], constant Params& p [[buffer(0)]]) {
    float2 t = float2(float(id & 1), float(id >> 1));
    V v;
    v.uv = t;
    v.pos = float4(mix(p.dest.x, p.dest.z, t.x), mix(p.dest.y, p.dest.w, t.y), 0, 1);
    return v;
}
float roll(float v, float4 tone) {
    float knee = tone.y, src = tone.z, tgt = tone.w;
    if (v <= knee || src <= tgt) return v;
    float ro = tgt - knee, ri = src - knee;
    if (ro <= 0) return tgt;
    float x = (v - knee) / ro, w = ri / ro;
    return knee + ro * x * (1 + x / (w * w)) / (1 + x);
}
fragment float4 image(V v [[stage_in]], constant Params& p [[buffer(0)]],
                      texture2d<float> picture [[texture(0)]], sampler picked [[sampler(0)]]) {
    float3 c = picture.sample(picked, v.uv).rgb * p.tone.x;
    float m = max(c.r, max(c.g, c.b));
    if (m > p.tone.y) c *= roll(m, p.tone) / m;
    return float4(c * p.out.x, 1);
}
bool inside(float2 q, float4 r) { return q.x >= r.x && q.x <= r.z && q.y >= r.y && q.y <= r.w; }
// The crop frame over the picture: the parts cut away dimmed, the
// frame's edge, thirds and corner handles in white.
fragment float4 overlay(V v [[stage_in]], constant Params& p [[buffer(0)]]) {
    float2 q = v.pos.xy;
    float u = p.style.y;
    float4 f = p.frame;
    float2 size = f.zw - f.xy;
    float line = 0;
    float h = 0.75 * u;
    if (inside(q, f + float4(-h, -h, h, h)) && !inside(q, f + float4(h, h, -h, -h))) line = 1;
    if (inside(q, f) && min(size.x, size.y) > 24 * u) {
        float2 t1 = f.xy + size / 3, t2 = f.xy + size * 2 / 3;
        float d = min(min(abs(q.x - t1.x), abs(q.x - t2.x)), min(abs(q.y - t1.y), abs(q.y - t2.y)));
        if (d <= 0.5 * u) line = max(line, 0.3);
    }
    float arm = min(14 * u, min(size.x, size.y) / 2);
    float t = 2 * u;
    for (int i = 0; i < 4; i++) {
        float2 c = float2((i & 1) ? f.z : f.x, (i & 2) ? f.w : f.y);
        float2 s = float2((i & 1) ? -1.0 : 1.0, (i & 2) ? -1.0 : 1.0);
        float2 d = (q - c) * s;
        if ((d.x >= -t && d.x <= arm && abs(d.y) <= t) || (d.y >= -t && d.y <= arm && abs(d.x) <= t)) line = 1;
    }
    if (line > 0) return float4(p.style.xxx * line, line);
    if (inside(q, p.shown) && !inside(q, f)) return float4(0, 0, 0, 0.6);
    return float4(0, 0, 0, 0);
}
";

/// The shader's parameters, as `Params` above.
#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    dest: [f32; 4],
    tone: [f32; 4],
    out: [f32; 4],
    frame: [f32; 4],
    shown: [f32; 4],
    style: [f32; 4],
}

impl Params {
    /// Only where to draw, with the rest left alone.
    const fn at(dest: [f32; 4]) -> Self {
        Self {
            dest,
            tone: [1.0, f32::MAX, 1.0, 1.0],
            out: [1.0, 0.0, 0.0, 0.0],
            frame: [0.0; 4],
            shown: [0.0; 4],
            style: [0.0; 4],
        }
    }
}

impl Shared {
    fn new() -> Result<Self, String> {
        let device = MTLCreateSystemDefaultDevice().ok_or("No Metal GPU")?;
        let queue = device.newCommandQueue().ok_or("No Metal command queue")?;
        let library = device
            .newLibraryWithSource_options_error(&NSString::from_str(SHADER), None)
            .map_err(|e| e.localizedDescription().to_string())?;
        let function = |name: &str| {
            library
                .newFunctionWithName(&NSString::from_str(name))
                .ok_or_else(|| format!("No shader {name}"))
        };
        let vertex = function("vs")?;
        let pipeline_of = |fragment: &str, blend: bool| {
            let described = MTLRenderPipelineDescriptor::new();
            described.setVertexFunction(Some(&vertex));
            let fragment = function(fragment)?;
            described.setFragmentFunction(Some(&fragment));
            // SAFETY: attachment 0 exists on every descriptor.
            let attachment = unsafe { described.colorAttachments().objectAtIndexedSubscript(0) };
            attachment.setPixelFormat(MTLPixelFormat::RGBA16Float);
            if blend {
                // Premultiplied alpha.
                attachment.setBlendingEnabled(true);
                attachment.setSourceRGBBlendFactor(MTLBlendFactor::One);
                attachment.setSourceAlphaBlendFactor(MTLBlendFactor::One);
                attachment.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
                attachment.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
            }
            device
                .newRenderPipelineStateWithDescriptor_error(&described)
                .map_err(|e| e.localizedDescription().to_string())
        };
        let pipeline = pipeline_of("image", false)?;
        let overlay = pipeline_of("overlay", true)?;
        let sampler = |filter, mip| {
            let described = MTLSamplerDescriptor::new();
            described.setMinFilter(MTLSamplerMinMagFilter::Linear);
            described.setMagFilter(filter);
            described.setMipFilter(mip);
            described.setSAddressMode(MTLSamplerAddressMode::ClampToEdge);
            described.setTAddressMode(MTLSamplerAddressMode::ClampToEdge);
            device
                .newSamplerStateWithDescriptor(&described)
                .ok_or_else(|| "No Metal sampler".to_owned())
        };
        let smooth = sampler(MTLSamplerMinMagFilter::Linear, MTLSamplerMipFilter::Linear)?;
        let sharp = sampler(MTLSamplerMinMagFilter::Nearest, MTLSamplerMipFilter::Linear)?;
        Ok(Self {
            device,
            queue,
            pipeline,
            overlay,
            smooth,
            sharp,
        })
    }

    /// The image as a texture with mipmaps, so it shrinks smoothly.
    fn texture(&self, pixels: &Pixels) -> Result<Retained<ProtocolObject<dyn MTLTexture>>, String> {
        let (width, height) = (pixels.width as usize, pixels.height as usize);
        // SAFETY: a plain descriptor.
        let described = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::RGBA16Float,
                width,
                height,
                true,
            )
        };
        let texture = self
            .device
            .newTextureWithDescriptor(&described)
            .ok_or("Couldn't make a texture of the image")?;
        let region = MTLRegion {
            origin: MTLOrigin { x: 0, y: 0, z: 0 },
            size: MTLSize {
                width,
                height,
                depth: 1,
            },
        };
        let bytes = NonNull::new(pixels.rgba.as_ptr().cast_mut())
            .ok_or("No pixels")?
            .cast();
        // SAFETY: `rgba` holds `height` rows of `width` RGBA half floats.
        unsafe {
            texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, bytes, width * 8);
        }
        if let Some(commands) = self.queue.commandBuffer()
            && let Some(blit) = commands.blitCommandEncoder()
        {
            blit.generateMipmapsForTexture(&texture);
            blit.endEncoding();
            commands.commit();
        }
        Ok(texture)
    }

    /// Draws `image` (its texture, how, and whether sharp) on black into
    /// `target`, and the crop frame over it as `overlay` says; the
    /// commands are to be committed.
    fn draw(
        &self,
        target: &ProtocolObject<dyn MTLTexture>,
        image: Option<(&Texture, Params, bool)>,
        overlay: Option<Params>,
    ) -> Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>> {
        let commands = self.queue.commandBuffer()?;
        let pass = MTLRenderPassDescriptor::renderPassDescriptor();
        // SAFETY: attachment 0 exists on every descriptor.
        let attachment = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
        attachment.setTexture(Some(target));
        attachment.setLoadAction(MTLLoadAction::Clear);
        attachment.setStoreAction(MTLStoreAction::Store);
        attachment.setClearColor(MTLClearColor {
            red: 0.0,
            green: 0.0,
            blue: 0.0,
            alpha: 1.0,
        });
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass)?;
        if let Some((texture, params, sharp)) = image {
            let sampler = if sharp { &self.sharp } else { &self.smooth };
            let bytes = NonNull::from(&params).cast();
            encoder.setRenderPipelineState(&self.pipeline);
            // SAFETY: `params` is the shader's `Params`, for the call; the
            // texture and sampler are live.
            unsafe {
                encoder.setVertexBytes_length_atIndex(bytes, size_of::<Params>(), 0);
                encoder.setFragmentBytes_length_atIndex(bytes, size_of::<Params>(), 0);
                encoder.setFragmentTexture_atIndex(Some(texture), 0);
                encoder.setFragmentSamplerState_atIndex(Some(sampler), 0);
                encoder.drawPrimitives_vertexStart_vertexCount(
                    MTLPrimitiveType::TriangleStrip,
                    0,
                    4,
                );
            }
        }
        if let Some(params) = overlay {
            let bytes = NonNull::from(&params).cast();
            encoder.setRenderPipelineState(&self.overlay);
            // SAFETY: `params` is the shader's `Params`, for the call.
            unsafe {
                encoder.setVertexBytes_length_atIndex(bytes, size_of::<Params>(), 0);
                encoder.setFragmentBytes_length_atIndex(bytes, size_of::<Params>(), 0);
                encoder.drawPrimitives_vertexStart_vertexCount(
                    MTLPrimitiveType::TriangleStrip,
                    0,
                    4,
                );
            }
        }
        encoder.endEncoding();
        Some(commands)
    }
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; the view doesn't
    // implement Drop.
    #[unsafe(super(NSView, NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HdrshotViewerView"]
    struct View;

    impl View {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        // The first click on a window in the background already presses a
        // button or drags the frame.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let flags = event.modifierFlags();
            let text = event
                .charactersIgnoringModifiers()
                .map_or_else(String::new, |t| t.to_string());
            let held = super::Held {
                command: flags.contains(NSEventModifierFlags::Command),
                control: flags.contains(NSEventModifierFlags::Control),
            };
            let code = event.keyCode();
            // A held Enter or Esc that closed the last crop view mustn't
            // save or close the next one.
            let repeat = event.isARepeat() && matches!(code, 36 | 53 | 76);
            if repeat && with(|v| v.crop.is_some()) == Some(true) {
                return;
            }
            if with(|v| v.crop_key(code, &text, held)) == Some(true) {
                return;
            }
            if let Some(action) = super::mac_key_action(code, &text, held) {
                with(|v| v.act(action));
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            with(|v| {
                let at = v.pixels_at(event);
                if v.crop.is_some() {
                    // A double-click is a press here: it doesn't switch
                    // full screen.
                    v.crop_event(at, CropEvent::Press);
                } else if event.clickCount() == 2 {
                    v.act(Action::FullScreen);
                } else {
                    v.pointer = Some(at);
                }
            });
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            with(|v| {
                if v.crop.is_some() {
                    let at = v.pixels_at(event);
                    v.crop_event(at, CropEvent::Move);
                } else {
                    v.drag(event);
                }
            });
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            with(|v| {
                if v.crop.is_some() {
                    let at = v.pixels_at(event);
                    v.crop_event(at, CropEvent::Release);
                } else {
                    v.pointer = None;
                }
            });
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            with(|v| {
                if v.crop.is_some() {
                    let at = v.pixels_at(event);
                    v.crop_event(at, CropEvent::Move);
                }
            });
        }

        // The right button pans a zoomed picture, as the left one does
        // outside the crop view.
        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            with(|v| v.pointer = Some(v.pixels_at(event)));
        }

        #[unsafe(method(rightMouseDragged:))]
        fn right_mouse_dragged(&self, event: &NSEvent) {
            with(|v| v.drag(event));
        }

        #[unsafe(method(rightMouseUp:))]
        fn right_mouse_up(&self, _event: &NSEvent) {
            with(|v| v.pointer = None);
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            with(|v| v.scroll(event));
        }

        #[unsafe(method(magnifyWithEvent:))]
        fn magnify(&self, event: &NSEvent) {
            with(|v| {
                let at = v.pixels_at(event);
                let at = v.in_view(at);
                v.zoom(1.0 + event.magnification() as f32, at);
            });
        }

        #[unsafe(method(smartMagnifyWithEvent:))]
        fn smart_magnify(&self, _event: &NSEvent) {
            with(|v| {
                let action = if v.camera.zoom.is_some() {
                    Action::Fit
                } else {
                    Action::Actual
                };
                v.act(action);
            });
        }

        #[unsafe(method(viewDidChangeBackingProperties))]
        fn backing_changed(&self) {
            with(Viewer::resized);
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: CGSize) {
            // SAFETY: NSView's own handling first.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            with(Viewer::resized);
        }
    }

    unsafe impl NSObjectProtocol for View {}

    unsafe impl NSWindowDelegate for View {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            let viewer = VIEWER.with(|cell| cell.try_borrow_mut().ok().and_then(|mut v| v.take()));
            if let Some(mut viewer) = viewer {
                // AppKit is still closing the window: it lives on until the
                // event is done, and calls the view no more.
                viewer.window.setDelegate(None);
                let _ = Retained::autorelease_ptr(viewer.window.clone());
                let closed = viewer.closed.take();
                let viewed = Viewed {
                    index: viewer.images.index,
                    full_screen: viewer.screen != Screen::Window,
                    cropped: viewer.cropped,
                };
                drop(viewer);
                if let Some(closed) = closed {
                    closed(Ok(viewed));
                }
            }
        }

        #[unsafe(method(windowDidChangeScreen:))]
        fn window_did_change_screen(&self, _notification: &NSNotification) {
            with(Viewer::display_changed);
        }

        #[unsafe(method(windowDidEnterFullScreen:))]
        fn window_did_enter_full_screen(&self, _notification: &NSNotification) {
            with(|v| {
                if v.screen == Screen::Window {
                    v.screen = Screen::FullSwitched;
                }
            });
        }

        #[unsafe(method(windowDidResignKey:))]
        fn window_did_resign_key(&self, _notification: &NSNotification) {
            // A drag ends when another window takes the mouse.
            with(|v| {
                v.pointer = None;
                if let Some(crop) = &mut v.crop
                    && crop.busy()
                {
                    crop.lost();
                    v.render();
                }
            });
        }

        #[unsafe(method(windowDidExitFullScreen:))]
        fn window_did_exit_full_screen(&self, _notification: &NSNotification) {
            with(|v| v.screen = Screen::Window);
        }
    }
);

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

type Texture = Retained<ProtocolObject<dyn MTLTexture>>;

/// What the pointer did in the crop view.
#[derive(Clone, Copy)]
enum CropEvent {
    Press,
    Move,
    Release,
}

/// The crop view's bar: a dimmed strip with a line of text and the
/// buttons, each a rounded layer with its label.
struct Bar {
    strip: Retained<CALayer>,
    text: Retained<CATextLayer>,
    buttons: Vec<(Button, Retained<CALayer>, Retained<CATextLayer>)>,
}

impl Bar {
    fn new(layout: &Layout) -> Self {
        let strip = CALayer::new();
        // Opaque, so a zoomed picture doesn't show behind the buttons.
        strip.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(0.0, 1.0).CGColor()));
        let text = label_layer();
        strip.addSublayer(&text);
        let buttons = layout
            .buttons
            .iter()
            .map(|&(button, _)| {
                let back = CALayer::new();
                back.setCornerRadius(8.0);
                let label = label_layer();
                let string = NSString::from_str(button.label());
                let string: &AnyObject = &string;
                // SAFETY: a text layer shows a string.
                unsafe { label.setString(Some(string)) };
                back.addSublayer(&label);
                strip.addSublayer(&back);
                (button, back, label)
            })
            .collect();
        Self {
            strip,
            text,
            buttons,
        }
    }
}

/// A text layer for the crop bar: one line, white at SDR white, centred.
fn label_layer() -> Retained<CATextLayer> {
    let label = CATextLayer::new();
    label.setFontSize(TEXT_SIZE);
    label.setForegroundColor(Some(&NSColor::whiteColor().CGColor()));
    // SAFETY: constants of the system.
    unsafe {
        label.setAlignmentMode(kCAAlignmentCenter);
        label.setTruncationMode(kCATruncationEnd);
    }
    label
}

/// The viewer's state, on the main thread.
struct Viewer {
    window: Retained<NSWindow>,
    view: Retained<View>,
    layer: Retained<CAMetalLayer>,
    /// The info line: a dark strip with the text on it.
    strip: Retained<CALayer>,
    label: Retained<CATextLayer>,
    gpu: Arc<Shared>,
    images: Images<Texture>,
    camera: Camera,
    roll_off: bool,
    pinned_info: bool,
    info_until: Option<Instant>,
    screen: Screen,
    /// Where the pointer was while dragging, in pixels.
    pointer: Option<(f32, f32)>,
    closed: Option<Closed>,
    /// Cropping, when the viewer was opened to crop, and its bar.
    crop: Option<Cropping>,
    bar: Option<Bar>,
    /// The part to keep, once Save is chosen.
    cropped: Option<Cropped>,
}

impl Viewer {
    fn new(
        mtm: MainThreadMarker,
        files: Vec<PathBuf>,
        index: usize,
        options: ViewOptions,
    ) -> Result<Self, String> {
        let screen = NSScreen::mainScreen(mtm);
        // Decoding starts first, while the GPU gets ready.
        let wake = || later(Self::receive);
        let images = Images::new(files, index, display_of(screen.as_deref()), options, wake);
        let gpu = shared()?;

        let area = screen.as_ref().map_or(
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(1280.0, 800.0)),
            |s| s.visibleFrame(),
        );
        let size = CGSize::new(area.size.width * 0.8, area.size.height * 0.8);
        let origin = CGPoint::new(
            area.origin.x + (area.size.width - size.width) / 2.0,
            area.origin.y + (area.size.height - size.height) / 2.0,
        );
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable;
        // SAFETY: a plain window; it is kept by the viewer, not released
        // by closing.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                CGRect::new(origin, size),
                style,
                NSBackingStoreType::Buffered,
                false,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenPrimary);
        window.setBackgroundColor(Some(&NSColor::blackColor()));

        let layer = CAMetalLayer::new();
        layer.setDevice(Some(&gpu.device));
        layer.setPixelFormat(MTLPixelFormat::RGBA16Float);
        layer.setWantsExtendedDynamicRangeContent(true);
        // SAFETY: a constant of the system.
        let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceExtendedLinearSRGB }));
        layer.setColorspace(space.as_deref());
        layer.setFramebufferOnly(true);

        let (strip, label) = info_strip();
        layer.addSublayer(&strip);
        let bar = options.crop.then(|| {
            let bar = Bar::new(&Layout::new((1, 1), 1.0));
            layer.addSublayer(&bar.strip);
            bar
        });

        let view: Retained<View> = {
            let frame = CGRect::new(CGPoint::new(0.0, 0.0), size);
            // SAFETY: NSView's initializer.
            unsafe { msg_send![View::alloc(mtm), initWithFrame: frame] }
        };
        // A layer-hosting view: the layer is the viewer's own.
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        window.setContentView(Some(&view));
        window.setDelegate(Some(ProtocolObject::from_ref(&*view)));
        window.makeFirstResponder(Some(&view));
        window.setAcceptsMouseMovedEvents(true);

        let mut viewer = Self {
            window,
            view,
            layer,
            strip,
            label,
            gpu,
            images,
            camera: Camera::default(),
            roll_off: false,
            pinned_info: false,
            info_until: None,
            screen: if options.full_screen {
                Screen::Full
            } else {
                Screen::Window
            },
            pointer: None,
            closed: None,
            crop: options.crop.then(Cropping::default),
            bar,
            cropped: None,
        };
        viewer.resized();
        Ok(viewer)
    }

    /// The view's size in pixels.
    fn screen_size(&self) -> (u32, u32) {
        let size = self.view.bounds().size;
        let scale = self.window.backingScaleFactor();
        (
            (size.width * scale).round().max(1.0) as u32,
            (size.height * scale).round().max(1.0) as u32,
        )
    }

    /// Where `event` happened in the view, in pixels from the top left.
    fn pixels_at(&self, event: &NSEvent) -> (f32, f32) {
        let point = self
            .view
            .convertPoint_fromView(event.locationInWindow(), None);
        let height = self.view.bounds().size.height;
        let scale = self.window.backingScaleFactor();
        (
            (point.x * scale) as f32,
            ((height - point.y) * scale) as f32,
        )
    }

    fn center(&self) -> (f32, f32) {
        let (w, h) = self.view_size();
        (w as f32 / 2.0, h as f32 / 2.0)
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
        Layout::new(self.screen_size(), self.window.backingScaleFactor() as f32)
    }

    /// The size of what the camera shows the picture in: the view, or
    /// above the crop bar when cropping.
    fn view_size(&self) -> (u32, u32) {
        if self.crop.is_some() {
            self.layout().room_size()
        } else {
            self.screen_size()
        }
    }

    /// `p`, in the view, as the camera takes it.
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

    /// A key in the crop view: Return and Enter save; Space, stepping and
    /// the info line do nothing. Whether it was the crop view's.
    fn crop_key(&mut self, code: u16, text: &str, held: super::Held) -> bool {
        if self.crop.is_none() || held.command {
            return false;
        }
        if matches!(code, 36 | 76) {
            self.crop_outcome(Outcome::Save);
            return true;
        }
        // Esc cancels, also full screen.
        if code == 53 {
            self.crop_outcome(Outcome::Cancel);
            return true;
        }
        matches!(
            super::mac_key_action(code, text, held),
            Some(
                Action::Close
                    | Action::Previous
                    | Action::Next
                    | Action::First
                    | Action::Last
                    | Action::Info
            )
        )
    }

    /// The pointer pressed, moved or let go at `p` in the crop view.
    fn crop_event(&mut self, p: (f32, f32), event: CropEvent) {
        let layout = self.layout();
        let placed = self.placed(&layout);
        let size = self.picture_size().unwrap_or((1, 1));
        let Some(crop) = &mut self.crop else { return };
        let outcome = match event {
            CropEvent::Press => crop.press(p, &layout, placed.as_ref(), size),
            CropEvent::Move => crop.moved(p, &layout, placed.as_ref(), size),
            CropEvent::Release => crop.release(p, &layout, size),
        };
        set_cursor(crop.pointing(p, &layout, placed.as_ref(), size));
        self.crop_outcome(outcome);
    }

    /// Does what the crop view asked for.
    fn crop_outcome(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::None => {}
            Outcome::Redraw => self.render(),
            Outcome::Cancel => close(),
            Outcome::Save => {
                let frame = self.crop.as_ref().and_then(|c| c.frame);
                if let (Some(frame), Some(size)) = (frame, self.picture_size()) {
                    self.cropped = Some(Cropped { frame, size });
                    close();
                }
            }
        }
    }

    fn act(&mut self, action: Action) {
        let center = self.center();
        match action {
            Action::Close => close(),
            Action::Escape => {
                if self.screen == Screen::FullSwitched {
                    toggle_full_screen();
                } else {
                    close();
                }
            }
            Action::FullScreen => toggle_full_screen(),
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

    fn pan(&mut self, delta: (f32, f32)) {
        if let Some(size) = self.picture_size()
            && self.camera.zoom.is_some()
        {
            self.camera.pan(delta, size, self.view_size());
            self.render();
        }
    }

    fn drag(&mut self, event: &NSEvent) {
        let point = self.pixels_at(event);
        if let Some(last) = self.pointer.replace(point) {
            self.pan((point.0 - last.0, point.1 - last.1));
        }
    }

    /// A trackpad's two fingers move the image; a mouse wheel zooms.
    fn scroll(&mut self, event: &NSEvent) {
        let (dx, dy) = (event.scrollingDeltaX(), event.scrollingDeltaY());
        if event.hasPreciseScrollingDeltas() {
            let scale = self.window.backingScaleFactor();
            self.pan(((dx * scale) as f32, (dy * scale) as f32));
        } else if dy != 0.0 {
            let at = self.in_view(self.pixels_at(event));
            self.zoom(ZOOM_STEP.powf((dy as f32).clamp(-3.0, 3.0)), at);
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
        let verb = if self.crop.is_some() { "Crop " } else { "" };
        let title = format!("{verb}{} - hdrshot", self.images.name());
        self.window.setTitle(&NSString::from_str(&title));
        self.flash_info();
    }

    /// Takes in what the loader made and puts it on the GPU.
    fn receive(&mut self) {
        let gpu = Arc::clone(&self.gpu);
        if self.images.receive(|pixels| gpu.texture(&pixels)) {
            if let (Some(crop), Some(image)) = (&mut self.crop, self.images.image()) {
                crop.start(image.full);
            }
            self.render();
        }
    }

    /// The window changed size or screen scale.
    fn resized(&mut self) {
        let (w, h) = self.screen_size();
        let scale = self.window.backingScaleFactor();
        self.layer.setContentsScale(scale);
        self.layer
            .setDrawableSize(CGSize::new(f64::from(w), f64::from(h)));
        self.strip.setContentsScale(scale);
        self.label.setContentsScale(scale);
        if let Some(bar) = &self.bar {
            bar.text.setContentsScale(scale);
            for (_, back, label) in &bar.buttons {
                back.setContentsScale(scale);
                label.setContentsScale(scale);
            }
        }
        self.render();
    }

    /// The window moved to another screen, or the screen changed: images
    /// are made again if it switched between HDR and SDR.
    fn display_changed(&mut self) {
        // `render` reads the screen.
        self.render();
    }

    /// Shows the info line for a moment.
    fn flash_info(&mut self) {
        self.info_until = Some(Instant::now() + INFO_TIME);
        if let Ok(when) = DispatchTime::try_from(INFO_TIME) {
            let _ = DispatchQueue::main().after(when, || {
                with(Self::info_timer);
            });
        }
    }

    fn info_timer(&mut self) {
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
        // The screen's headroom changes with its brightness and settings.
        let display = display_of(self.window.screen().as_deref());
        if display.hdr == self.images.display.hdr {
            self.images.display = display;
        } else {
            self.images.set_display(display);
            self.images.request();
        }
        let screen = self.screen_size();
        self.draw_info(screen);
        if self.crop.is_some() {
            self.render_crop(screen);
            return;
        }
        let image = self.images.image().map(|image| {
            let display = &self.images.display;
            let rect = self.camera.rect(image.size, screen);
            let scale = image.look.scale(display);
            let tone = Tone::new(scale, image.look.max * scale, display, self.roll_off);
            let params = Params {
                tone: [tone.scale, tone.knee, tone.source_peak, tone.target_peak],
                out: [out_scale(display), 0.0, 0.0, 0.0],
                ..Params::at(clip_rect(rect, screen))
            };
            // Pixel for pixel or closer: sharp pixels, not blurred.
            let sharp = self.camera.scale(image.size, screen) >= 2.0;
            (&image.texture, params, sharp)
        });
        let Some(drawable) = self.layer.nextDrawable() else {
            return;
        };
        if let Some(commands) = self.gpu.draw(&drawable.texture(), image, None) {
            commands.presentDrawable(ProtocolObject::from_ref(&*drawable));
            commands.commit();
        }
    }

    /// Draws the crop view: the picture above the bar, the frame over it,
    /// and the bar.
    fn render_crop(&self, screen: (u32, u32)) {
        let layout = self.layout();
        self.draw_bar(&layout, screen);
        let display = &self.images.display;
        let drawn = self
            .images
            .image()
            .zip(self.placed(&layout))
            .map(|(image, placed)| {
                let scale = image.look.scale(display);
                let tone = Tone::new(scale, image.look.max * scale, display, self.roll_off);
                let shown = placed.shown;
                let rect = [shown.left, shown.top, shown.right, shown.bottom];
                let params = Params {
                    tone: [tone.scale, tone.knee, tone.source_peak, tone.target_peak],
                    out: [out_scale(display), 0.0, 0.0, 0.0],
                    ..Params::at(clip_rect(rect, screen))
                };
                let sharp = image.size.0 as f32 / (shown.right - shown.left).max(1.0) <= 0.5;
                let overlay = self.crop.as_ref().and_then(|c| c.frame).map(|frame| {
                    let f = placed.to_screen(frame);
                    Params {
                        frame: [f.left, f.top, f.right, f.bottom],
                        shown: rect,
                        // SDR white is 1.0 in the layer.
                        style: [1.0, layout.unit, 0.0, 0.0],
                        ..Params::at(clip_rect(
                            [0.0, 0.0, screen.0 as f32, screen.1 as f32],
                            screen,
                        ))
                    }
                });
                ((&image.texture, params, sharp), overlay)
            });
        let Some(drawable) = self.layer.nextDrawable() else {
            return;
        };
        let (image, overlay) = drawn.map_or((None, None), |(i, o)| (Some(i), o));
        if let Some(commands) = self.gpu.draw(&drawable.texture(), image, overlay) {
            commands.presentDrawable(ProtocolObject::from_ref(&*drawable));
            commands.commit();
        }
    }

    /// Places the crop bar and shows its text and buttons.
    fn draw_bar(&self, layout: &Layout, screen: (u32, u32)) {
        let (Some(crop), Some(bar)) = (&self.crop, &self.bar) else {
            return;
        };
        let scale = f64::from(layout.unit);
        let height = f64::from(screen.1);
        // Layers count from the bottom, in points.
        let frame = |a: Area, bottom: f32| {
            CGRect::new(
                CGPoint::new(
                    f64::from(a.left) / scale,
                    f64::from(bottom - a.bottom) / scale,
                ),
                CGSize::new(f64::from(a.width()) / scale, f64::from(a.height()) / scale),
            )
        };
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        bar.strip.setFrame(CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(
                f64::from(layout.bar.width()) / scale,
                (height - f64::from(layout.bar.top)) / scale,
            ),
        ));
        let error = self.images.error().cloned();
        let text = NSString::from_str(&crop.text(&self.images.name(), error.as_deref()));
        let text: &AnyObject = &text;
        // SAFETY: a text layer shows a string.
        unsafe { bar.text.setString(Some(text)) };
        bar.text
            .setFrame(centred_line(frame(layout.text, layout.bar.bottom)));
        for ((button, area), (_, back, label)) in layout.buttons.iter().zip(&bar.buttons) {
            let (on, hover) = crop.looks(*button);
            let white = match (button, on, hover) {
                (_, true, _) => 0.42,
                (Button::Save, false, true) => 0.4,
                (Button::Save, false, false) => 0.3,
                (_, false, true) => 0.26,
                (_, false, false) => 0.14,
            };
            back.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(white, 1.0).CGColor()));
            let rect = frame(*area, layout.bar.bottom);
            back.setFrame(rect);
            label.setFrame(centred_line(CGRect::new(CGPoint::new(0.0, 0.0), rect.size)));
        }
        CATransaction::commit();
    }

    /// Places the info line at the bottom, or hides it.
    fn draw_info(&self, screen: (u32, u32)) {
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        let visible = self.info_visible() && self.crop.is_none();
        self.strip.setHidden(!visible);
        if visible {
            let (line, hint) = self.images.info_lines(screen, &self.camera, self.roll_off);
            let text = NSString::from_str(&format!("{line}\n{hint}"));
            let text: &AnyObject = &text;
            // SAFETY: a text layer shows a string.
            unsafe { self.label.setString(Some(text)) };
            let width = self.view.bounds().size.width;
            self.strip.setFrame(CGRect::new(
                CGPoint::new(0.0, 0.0),
                CGSize::new(width, STRIP_HEIGHT),
            ));
            // Two lines, centred in the strip; layers count from the bottom.
            let height = (TEXT_SIZE * 2.6).ceil();
            self.label.setFrame(CGRect::new(
                CGPoint::new(8.0, (STRIP_HEIGHT - height) / 2.0),
                CGSize::new((width - 16.0).max(0.0), height),
            ));
        }
        CATransaction::commit();
    }
}

/// Closes the viewer's window, after what runs now and with the viewer
/// let go of, as AppKit calls back.
fn close() {
    DispatchQueue::main().exec_async(|| {
        if let Some(window) = with(|v| v.window.clone()) {
            window.close();
        }
    });
}

/// The info line's dimmed strip, and its text: two lines, the details
/// and then the keys.
fn info_strip() -> (Retained<CALayer>, Retained<CATextLayer>) {
    let strip = CALayer::new();
    strip.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(0.0, 0.55).CGColor()));
    let label = CATextLayer::new();
    label.setFontSize(TEXT_SIZE);
    // White at SDR white, as macOS shows white in apps.
    label.setForegroundColor(Some(&NSColor::whiteColor().CGColor()));
    // SAFETY: constants of the system.
    unsafe {
        label.setAlignmentMode(kCAAlignmentCenter);
        label.setTruncationMode(kCATruncationEnd);
    }
    label.setWrapped(true);
    strip.addSublayer(&label);
    (strip, label)
}

/// Switches full screen, as [`close`] does.
fn toggle_full_screen() {
    DispatchQueue::main().exec_async(|| {
        if let Some(window) = with(|v| v.window.clone()) {
            window.toggleFullScreen(None);
        }
    });
}

/// What `screen` shows: HDR if it can show headroom above SDR white, up
/// to the headroom it has now, at its current brightness (the most it
/// could have until macOS gives the window its EDR headroom). SDR white is
/// [`EDR_WHITE`], as the layer is scaled to it.
fn display_of(screen: Option<&NSScreen>) -> Display {
    let (potential, now) = screen.map_or((1.0, 1.0), |s| {
        (
            s.maximumPotentialExtendedDynamicRangeColorComponentValue(),
            s.maximumExtendedDynamicRangeColorComponentValue(),
        )
    });
    let headroom = if now > 1.0 { now } else { potential };
    Display {
        hdr: potential >= MIN_HEADROOM,
        peak: headroom as f32 * EDR_WHITE,
        sdr_white: EDR_WHITE,
    }
}

/// The multiplier from scRGB into the layer's units: SDR white is 1.0
/// there. SDR pictures are made with white at 1.0 already.
fn out_scale(display: &Display) -> f32 {
    if display.hdr { 1.0 / EDR_WHITE } else { 1.0 }
}

/// One line of text in `rect`, centred up and down: a text layer draws
/// from its top.
fn centred_line(rect: CGRect) -> CGRect {
    let height = (TEXT_SIZE * 1.3).ceil().min(rect.size.height);
    CGRect::new(
        CGPoint::new(
            rect.origin.x,
            rect.origin.y + (rect.size.height - height) / 2.0,
        ),
        CGSize::new(rect.size.width, height),
    )
}

/// Shows the cursor for what the pointer points at.
#[expect(deprecated, reason = "the frame resize cursors need macOS 15")]
fn set_cursor(pointing: Pointing) {
    let cursor = match pointing {
        Pointing::Nothing => NSCursor::arrowCursor(),
        Pointing::Button => NSCursor::pointingHandCursor(),
        Pointing::Frame(grip) => match grip {
            Grip::Move => NSCursor::openHandCursor(),
            Grip::New | Grip::Corner { .. } => NSCursor::crosshairCursor(),
            Grip::Left | Grip::Right => NSCursor::resizeLeftRightCursor(),
            Grip::Top | Grip::Bottom => NSCursor::resizeUpDownCursor(),
        },
    };
    cursor.set();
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws a 2×2 image into a 4×4 target through the real shader and
    /// reads it back: the image fills the middle, scaled into the layer's
    /// units, rolled off where asked. Skipped without a Metal GPU.
    #[test]
    fn draws_hdr_values() {
        let Ok(gpu) = Shared::new() else {
            eprintln!("no Metal GPU, skipped");
            return;
        };
        if !gpu.device.hasUnifiedMemory() {
            return eprintln!("no unified memory to read back, skipped");
        }
        let one = half::f16::ONE.to_bits();
        let bright = half::f16::from_f32(10.0).to_bits();
        let pixels = Pixels {
            width: 2,
            height: 2,
            full: (2, 2),
            rgba: [bright, bright, bright, one].repeat(4),
            look: super::super::load::Look {
                hdr: true,
                white: None,
                max: 10.0,
            },
            took: Duration::ZERO,
        };
        let image = gpu.texture(&pixels).expect("texture");
        // SAFETY: a plain descriptor.
        let described = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::RGBA16Float,
                4,
                4,
                false,
            )
        };
        described.setUsage(objc2_metal::MTLTextureUsage::RenderTarget);
        described.setStorageMode(objc2_metal::MTLStorageMode::Shared);
        let target = gpu
            .device
            .newTextureWithDescriptor(&described)
            .expect("target");
        let display = Display {
            hdr: true,
            peak: 4.0 * EDR_WHITE,
            sdr_white: EDR_WHITE,
        };
        let read = |roll_off: bool| {
            let tone = Tone::new(1.0, 10.0, &display, roll_off);
            let params = Params {
                tone: [tone.scale, tone.knee, tone.source_peak, tone.target_peak],
                out: [out_scale(&display), 0.0, 0.0, 0.0],
                ..Params::at(clip_rect([1.0, 1.0, 3.0, 3.0], (4, 4)))
            };
            let commands = gpu
                .draw(&target, Some((&image, params, true)), None)
                .expect("draw");
            commands.commit();
            commands.waitUntilCompleted();
            let mut out = [0u16; 4 * 4 * 4];
            let region = MTLRegion {
                origin: MTLOrigin { x: 0, y: 0, z: 0 },
                size: MTLSize {
                    width: 4,
                    height: 4,
                    depth: 1,
                },
            };
            // SAFETY: `out` holds 4 rows of 4 RGBA half floats.
            unsafe {
                target.getBytes_bytesPerRow_fromRegion_mipmapLevel(
                    NonNull::from(&mut out).cast(),
                    4 * 8,
                    region,
                    0,
                );
            }
            out.map(|v| half::f16::from_bits(v).to_f32())
        };
        let at = |out: &[f32], x: usize, y: usize| out[(y * 4 + x) * 4];
        // As in the file: 10.0 scRGB (800 nits) is 8.0 times SDR white.
        let shown = read(false);
        assert!((at(&shown, 1, 1) - 8.0).abs() < 0.01, "{shown:?}");
        assert!((at(&shown, 2, 2) - 8.0).abs() < 0.01);
        assert!(at(&shown, 0, 0).abs() < 1e-6);
        assert!(at(&shown, 3, 3).abs() < 1e-6);
        // Rolled off to the display's peak, 4.0 times SDR white.
        let rolled = read(true);
        assert!((at(&rolled, 1, 1) - 4.0).abs() < 0.01, "{rolled:?}");
    }
}
