//! The details a bug report needs, as plain text the user copies and
//! pastes: the version, the system, each screen's HDR state, the settings
//! and the last screenshots taken. It holds no file contents and no paths
//! beyond file names.

use crate::capture;

/// The report, for `surface` ("Desktop app" or "Command line"), with
/// `settings` as name and value pairs.
pub fn report(surface: &str, settings: &[(&str, String)]) -> String {
    let mut lines = vec![
        format!("hdrshot {} ({surface})", env!("CARGO_PKG_VERSION")),
        format!("System: {}", os_version()),
    ];
    let screens = capture::screens_report();
    if !screens.is_empty() {
        lines.push("Screens:".to_owned());
        lines.extend(screens.into_iter().map(|s| format!("  {s}")));
    }
    if !settings.is_empty() {
        lines.push("Settings:".to_owned());
        lines.extend(
            settings
                .iter()
                .map(|(name, value)| format!("  {name}: {value}")),
        );
    }
    let shots = capture::history::lines();
    if capture::SUPPORTED {
        if shots.is_empty() {
            lines.push("Screenshots since start: none".to_owned());
        } else {
            lines.push(format!(
                "Last screenshots since start (up to {}, newest last):",
                capture::history::MAX
            ));
            lines.extend(shots.into_iter().map(|s| format!("  {s}")));
        }
    }
    lines.join("\n")
}

/// The operating system and its version, as precise as it is known, e.g.
/// "Windows 11 Pro 24H2, build 26100.2605".
pub fn os_version() -> String {
    #[cfg(windows)]
    {
        windows_version().unwrap_or_else(|| "Windows".to_owned())
    }
    #[cfg(not(windows))]
    {
        format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
    }
}

#[cfg(windows)]
fn windows_version() -> Option<String> {
    use windows::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
    };
    use windows::core::{HSTRING, w};

    let key = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let text = |name: &str| -> Option<String> {
        let mut buffer = [0u16; 256];
        let mut size = std::mem::size_of_val(&buffer) as u32;
        // SAFETY: the buffer and its size in bytes are passed together.
        let result = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key,
                &HSTRING::from(name),
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if result.is_err() {
            return None;
        }
        let len = (size as usize / 2).saturating_sub(1).min(buffer.len());
        Some(String::from_utf16_lossy(&buffer[..len]))
    };
    let number = |name: &str| -> Option<u32> {
        let mut value = 0u32;
        let mut size = 4u32;
        // SAFETY: a DWORD read into a u32 of that size.
        let result = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key,
                &HSTRING::from(name),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut value as *mut u32).cast()),
                Some(&mut size),
            )
        };
        result.is_ok().then_some(value)
    };
    let build = text("CurrentBuild")?;
    // Windows 11 still says "Windows 10" in ProductName.
    let mut product = text("ProductName").unwrap_or_else(|| "Windows".to_owned());
    if build.parse::<u32>().is_ok_and(|b| b >= 22000) {
        product = product.replace("Windows 10", "Windows 11");
    }
    let mut version = product;
    if let Some(display) = text("DisplayVersion") {
        version = format!("{version} {display}");
    }
    let build = match number("UBR") {
        Some(ubr) => format!("{build}.{ubr}"),
        None => build,
    };
    Some(format!("{version}, build {build}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_has_the_version_and_settings() {
        let report = report("Command line", &[("Output", "HDR PNG".to_owned())]);
        assert!(report.starts_with(&format!(
            "hdrshot {} (Command line)",
            env!("CARGO_PKG_VERSION")
        )));
        assert!(report.contains("\nSystem: "));
        assert!(report.contains("Settings:\n  Output: HDR PNG"));
    }
}
