//! Times each stage of taking a screenshot on Windows. Not shipped.
#[cfg(windows)]
fn main() {
    use hdrshot_core::capture::{self, imp};
    use hdrshot_core::*;
    use std::time::Instant;
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromWindow};
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let wait = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(3u64);
    println!("Taking a screenshot in {wait} s: bring a game or HDR picture to the front.");
    std::thread::sleep(std::time::Duration::from_secs(wait));
    let dir = std::env::temp_dir().join("hdrshot-timings");
    let _ = std::fs::remove_dir_all(&dir);
    println!(
        "CPU threads: {}",
        std::thread::available_parallelism().map_or(0, |n| n.get())
    );
    let all = Instant::now();
    imp::dpi_aware();
    let t = Instant::now();
    let monitor = unsafe { MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY) };
    let frame = imp::capture(monitor).unwrap();
    println!(
        "capture (DXGI)        {:>6} ms  {}x{} hdr={}",
        t.elapsed().as_millis(),
        frame.width,
        frame.height,
        frame.hdr
    );
    let options = capture::Options {
        folder: dir.clone(),
        ..Default::default()
    };
    let t = Instant::now();
    let path = imp::save(&frame, &options, "Timings").unwrap();
    // A file given second, such as a real game screenshot, is converted instead.
    let path = match std::env::args().nth(2) {
        Some(file) => {
            let copy = dir.join("given.jxr");
            std::fs::copy(file, &copy).unwrap();
            copy
        }
        None => path,
    };
    let size = std::fs::metadata(&path).unwrap().len();
    println!(
        "save JPEG XR (WIC)    {:>6} ms  {} MB",
        t.elapsed().as_millis(),
        size / 1_000_000
    );
    let t = Instant::now();
    let bytes = std::fs::read(&path).unwrap();
    let image = input::decode(&bytes, &InputOptions::default()).unwrap();
    println!("read + decode JPEG XR {:>6} ms", t.elapsed().as_millis());
    drop(image);
    for (name, output) in [
        (
            "HDR PNG",
            Output::Hdr(HdrFormat::Png(PngOptions::default())),
        ),
        (
            "HDR JPEG XL",
            Output::Hdr(HdrFormat::Jxl(Precision::TenBit)),
        ),
        ("HDR AVIF", Output::Hdr(HdrFormat::Avif(Default::default()))),
        ("Ultra HDR JPEG", Output::Hdr(HdrFormat::UltraHdr)),
        ("SDR JPEG", Output::Sdr(SdrFormat::Jpeg { quality: 90 })),
    ] {
        let o = ConvertOptions {
            output,
            output_dir: Some(dir.join(name)),
            ..Default::default()
        };
        let t = Instant::now();
        let out = convert_file(&path, &o).unwrap();
        let file = out.hdr.or(out.sdr).unwrap();
        let size = std::fs::metadata(&file).unwrap().len();
        println!(
            "convert to {name:<14} {:>6} ms  {} KB (incl. read + decode)",
            t.elapsed().as_millis(),
            size / 1000
        );
    }
    let t = Instant::now();
    let png = share::discord_png(&path, &ConvertOptions::default()).unwrap();
    println!(
        "Discord PNG from file {:>6} ms  {} KB",
        t.elapsed().as_millis(),
        png.len() / 1000
    );
    println!("total                 {:>6} ms", all.elapsed().as_millis());
    let _ = std::fs::remove_dir_all(&dir);
}
#[cfg(not(windows))]
fn main() {}
