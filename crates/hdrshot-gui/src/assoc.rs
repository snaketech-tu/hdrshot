//! Making hdrshot the app that opens HDR-only formats (JPEG XR, OpenEXR and
//! Radiance HDR), and listing it under "Open with" for every other format
//! it reads (JPEG XL, AVIF, HEIC, PNG and JPEG) without becoming their
//! default: those are everyday formats, mostly SDR, that other apps should
//! keep opening. On Windows this also adds "Convert with hdrshot" to the
//! right-click menu of every type but PNG and JPEG.
//!
//! Windows doesn't let programs take over a file type on their own: the app
//! registers itself as able to open these types, then the user confirms the
//! choice for each default type in the Settings page this opens. On Linux
//! the defaults are set with `xdg-mime`. On macOS the app bundle declares
//! the types it opens, and Finder's "Open With" and "Get Info" set the
//! default, so there is nothing to do here.

/// Whether this platform supports setting the default from inside the app.
pub const SUPPORTED: bool = cfg!(any(windows, all(unix, not(target_os = "macos"))));

/// The types hdrshot offers to open by default, for the Settings page.
pub const DEFAULTS: &str = ".jxr, .exr and .hdr";

/// What the Settings button does, behind its (i).
pub const EXPLANATION: &str = if cfg!(windows) {
    "Makes hdrshot the app that opens JPEG XR (.jxr, .wdp), OpenEXR (.exr) \
     and Radiance HDR (.hdr) files when you double-click them; Windows asks \
     you to confirm each type. JPEG XL, AVIF, HEIC, PNG and JPEG files only \
     get hdrshot under Open with, so the apps you use for them stay their \
     default. Convert with hdrshot is added to the right-click menu of every \
     type but PNG and JPEG."
} else {
    "Makes hdrshot the app that opens JPEG XR (.jxr, .wdp), OpenEXR (.exr) \
     and Radiance HDR (.hdr) files when you double-click them. JPEG XL, \
     AVIF, HEIC, PNG and JPEG files only get hdrshot under Open with, so the \
     apps you use for them stay their default."
};

pub enum Outcome {
    /// hdrshot now opens the default types.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Done,
    /// The system's settings were opened for the user to confirm.
    #[cfg_attr(not(windows), allow(dead_code))]
    Confirm,
}

#[cfg(windows)]
mod imp {
    use std::io;

    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

    use super::Outcome;

    const PROG_ID: &str = "hdrshot.jxr";
    const CLASSES: &str = r"Software\Classes";
    const CAPABILITIES: &str = r"Software\hdrshot\Capabilities";
    /// The registration of versions before the rename. Its file type is kept
    /// and pointed at this program, because Windows remembers the user's
    /// choice by this name and doesn't let programs change that choice.
    const OLD_PROG_ID: &str = "jxr2png.jxr";
    const OLD_APP: &str = r"Software\jxr2png";
    /// The right-click menu entry's key.
    const CONVERT_VERB: &str = "hdrshot.convert";

    /// What hdrshot is for a file type.
    #[derive(Clone, Copy, PartialEq)]
    enum Role {
        /// An HDR-only format: hdrshot offers to be its default.
        Default,
        /// Under "Open with", with "Convert with hdrshot".
        Listed,
        /// Under "Open with" only: most of these files are SDR.
        Everyday,
    }

    /// Every type hdrshot reads, with its file type, that type's name and
    /// hdrshot's role.
    const TYPES: [(&str, &str, &str, Role); 12] = [
        (".jxr", PROG_ID, "JPEG XR image", Role::Default),
        (".wdp", PROG_ID, "JPEG XR image", Role::Default),
        (".exr", "hdrshot.exr", "OpenEXR image", Role::Default),
        (".hdr", "hdrshot.hdr", "Radiance HDR image", Role::Default),
        (".jxl", "hdrshot.jxl", "JPEG XL image", Role::Listed),
        (".avif", "hdrshot.avif", "AVIF image", Role::Listed),
        (".heic", "hdrshot.heic", "HEIC image", Role::Listed),
        (".heif", "hdrshot.heic", "HEIC image", Role::Listed),
        (".hif", "hdrshot.heic", "HEIC image", Role::Listed),
        (".png", "hdrshot.png", "PNG image", Role::Everyday),
        (".jpg", "hdrshot.jpg", "JPEG image", Role::Everyday),
        (".jpeg", "hdrshot.jpg", "JPEG image", Role::Everyday),
    ];

    /// Whether hdrshot opens `.jxr`, `.exr` and `.hdr` files; `.wdp` is
    /// left out, as few files have it.
    pub fn is_default() -> bool {
        [".jxr", ".exr", ".hdr"].into_iter().all(opens)
    }

    fn opens(ext: &str) -> bool {
        let ours = |id: &str| {
            TYPES
                .iter()
                .any(|&(e, prog_id, ..)| e == ext && prog_id == id)
                || id == OLD_PROG_ID
        };
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let choice = user
            .open_subkey(format!(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{ext}\UserChoice"
            ))
            .and_then(|k| k.get_value::<String, _>("ProgId"));
        match choice {
            Ok(prog_id) => ours(&prog_id),
            // Without a choice made in Windows, the class default applies.
            Err(_) => user
                .open_subkey(format!(r"{CLASSES}\{ext}"))
                .and_then(|k| k.get_value::<String, _>(""))
                .is_ok_and(|v| ours(&v)),
        }
    }

    /// Point an existing registration at this copy of the program, in case
    /// it was moved since.
    pub fn refresh() {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let registered = |id: &str| user.open_subkey(format!(r"{CLASSES}\{id}")).is_ok();
        if registered(PROG_ID) || registered(OLD_PROG_ID) {
            let _ = register();
        }
    }

    pub fn make_default() -> Result<Outcome, String> {
        register().map_err(|e| format!("Could not register hdrshot: {e}"))?;
        if is_default() {
            return Ok(Outcome::Done);
        }
        // Windows 11 opens hdrshot's own page; Windows 10 the general one.
        std::process::Command::new("explorer")
            .arg("ms-settings:defaultapps?registeredAppUser=hdrshot")
            .spawn()
            .map_err(|e| format!("Could not open Settings: {e}"))?;
        Ok(Outcome::Confirm)
    }

    fn register() -> io::Result<()> {
        let exe = std::env::current_exe()?.display().to_string();
        let user = RegKey::predef(HKEY_CURRENT_USER);

        let set_command = |prog_id: &str, name: &str| -> io::Result<()> {
            let (prog, _) = user.create_subkey(format!(r"{CLASSES}\{prog_id}"))?;
            prog.set_value("", &name)?;
            prog.create_subkey("DefaultIcon")?
                .0
                .set_value("", &format!("\"{exe}\",0"))?;
            prog.create_subkey(r"shell\open\command")?
                .0
                .set_value("", &format!("\"{exe}\" \"%1\""))
        };
        set_command(PROG_ID, "JPEG XR image")?;
        if user
            .open_subkey(format!(r"{CLASSES}\{OLD_PROG_ID}"))
            .is_ok()
        {
            set_command(OLD_PROG_ID, "JPEG XR image")?;
            // Listed once in Settings, under the new name.
            let _ = user
                .open_subkey_with_flags(r"Software\RegisteredApplications", KEY_SET_VALUE)
                .and_then(|k| k.delete_value("jxr2png"));
            let _ = user.delete_subkey_all(OLD_APP);
        }

        for (ext, prog_id, name, role) in TYPES {
            set_command(prog_id, name)?;
            let (key, _) = user.create_subkey(format!(r"{CLASSES}\{ext}"))?;
            key.create_subkey("OpenWithProgids")?
                .0
                .set_value(prog_id, &"")?;
            // Become the default where Windows hasn't recorded a choice yet.
            if role == Role::Default && key.get_value::<String, _>("").is_err() {
                key.set_value("", &prog_id)?;
            }
        }

        // "Convert with hdrshot" in the right-click menu, which converts with
        // the saved settings. On Windows 11 it is under "Show more options".
        let convertible = TYPES.iter().filter(|t| t.3 != Role::Everyday);
        for &(ext, ..) in convertible {
            let (verb, _) = user.create_subkey(format!(
                r"{CLASSES}\SystemFileAssociations\{ext}\shell\{CONVERT_VERB}"
            ))?;
            verb.set_value("", &"Convert with hdrshot")?;
            verb.set_value("Icon", &format!("\"{exe}\",0"))?;
            // One launch per selected file, with no limit on how many; the
            // running window gathers them into one batch.
            verb.set_value("MultiSelectModel", &"Player")?;
            verb.create_subkey("command")?.0.set_value(
                "",
                &format!("\"{exe}\" {} \"%1\"", crate::single::CONVERT_FLAG),
            )?;
        }

        let (caps, _) = user.create_subkey(CAPABILITIES)?;
        caps.set_value("ApplicationName", &"hdrshot")?;
        caps.set_value("ApplicationDescription", &"HDR image tool")?;
        let (associations, _) = caps.create_subkey("FileAssociations")?;
        for (ext, prog_id, ..) in TYPES {
            associations.set_value(ext, &prog_id)?;
        }
        user.create_subkey(r"Software\RegisteredApplications")?
            .0
            .set_value("hdrshot", &CAPABILITIES)?;

        // SAFETY: plain notification call with no pointers to keep alive.
        unsafe {
            use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
            SHChangeNotify(
                SHCNE_ASSOCCHANGED as i32,
                SHCNF_IDLIST,
                std::ptr::null(),
                std::ptr::null(),
            );
        }
        Ok(())
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use std::path::PathBuf;
    use std::process::Command;

    use super::Outcome;

    const DESKTOP_FILE: &str = "hdrshot.desktop";
    /// The file of versions before the rename, replaced by the new one.
    const OLD_DESKTOP_FILE: &str = "jxr2png.desktop";
    /// The HDR-only types, which hdrshot is made the default for.
    const DEFAULT_TYPES: [&str; 4] = [
        "image/vnd.ms-photo",
        "image/jxr",
        "image/x-exr",
        "image/vnd.radiance",
    ];
    /// Listed in the desktop file, so hdrshot is under "Open with" for
    /// them; only `DEFAULT_TYPES` are made the default.
    const MIME_TYPES: &str = "image/vnd.ms-photo;image/jxr;image/x-exr;image/vnd.radiance;\
                              image/jxl;image/avif;image/heic;image/heif;image/png;image/jpeg;";

    fn default_app(mime: &str) -> Option<String> {
        Command::new("xdg-mime")
            .args(["query", "default", mime])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    }

    /// Whether hdrshot opens JPEG XR, OpenEXR and Radiance HDR files;
    /// `image/jxr` is only another name for the first.
    pub fn is_default() -> bool {
        ["image/vnd.ms-photo", "image/x-exr", "image/vnd.radiance"]
            .into_iter()
            .all(|mime| {
                default_app(mime).is_some_and(|app| app == DESKTOP_FILE || app == OLD_DESKTOP_FILE)
            })
    }

    pub fn refresh() {
        let old = data_home().map(|d| d.join("applications").join(OLD_DESKTOP_FILE));
        if let Some(old) = old.filter(|p| p.exists()) {
            if write_desktop_file().is_err() {
                return;
            }
            if default_app(DEFAULT_TYPES[0]).is_some_and(|app| app == OLD_DESKTOP_FILE) {
                let _ = Command::new("xdg-mime")
                    .args(["default", DESKTOP_FILE])
                    .args(DEFAULT_TYPES)
                    .status();
            }
            let _ = std::fs::remove_file(old);
            if let Some(data) = data_home() {
                let _ = std::fs::remove_file(data.join("icons/hicolor/256x256/apps/jxr2png.png"));
            }
        } else if desktop_file().is_some_and(|p| p.exists()) {
            let _ = write_desktop_file();
        }
    }

    pub fn make_default() -> Result<Outcome, String> {
        write_desktop_file().map_err(|e| format!("Could not install hdrshot.desktop: {e}"))?;
        let status = Command::new("xdg-mime")
            .args(["default", DESKTOP_FILE])
            .args(DEFAULT_TYPES)
            .status()
            .map_err(|e| format!("Could not run xdg-mime: {e}"))?;
        if !status.success() {
            return Err("xdg-mime could not set the default app.".into());
        }
        Ok(Outcome::Done)
    }

    fn data_home() -> Option<PathBuf> {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    }

    fn desktop_file() -> Option<PathBuf> {
        Some(data_home()?.join("applications").join(DESKTOP_FILE))
    }

    fn write_desktop_file() -> std::io::Result<()> {
        let path = desktop_file().ok_or(std::io::ErrorKind::NotFound)?;
        let exe = std::env::current_exe()?;
        // Quoted as the Desktop Entry spec requires.
        let exe = exe
            .display()
            .to_string()
            .replace('\\', "\\\\\\\\")
            .replace('"', "\\\\\"")
            .replace('`', "\\\\`")
            .replace('$', "\\\\$");
        // The icon goes where desktops look up `Icon=hdrshot`.
        if let Some(data) = data_home() {
            let icons = data.join("icons/hicolor/256x256/apps");
            std::fs::create_dir_all(&icons)?;
            std::fs::write(icons.join("hdrshot.png"), crate::ICON_PNG)?;
        }
        std::fs::create_dir_all(path.parent().expect("has parent"))?;
        std::fs::write(
            &path,
            format!(
                "[Desktop Entry]\n\
                 Type=Application\n\
                 Name=hdrshot\n\
                 Comment=HDR image tool\n\
                 Icon=hdrshot\n\
                 Exec=\"{exe}\" %F\n\
                 MimeType={MIME_TYPES}\n\
                 Categories=Graphics;\n\
                 Terminal=false\n"
            ),
        )?;
        let _ = Command::new("update-desktop-database")
            .arg(path.parent().expect("has parent"))
            .status();
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::Outcome;

    pub fn is_default() -> bool {
        false
    }

    pub fn refresh() {}

    pub fn make_default() -> Result<Outcome, String> {
        Err("Not supported on macOS.".into())
    }
}

pub use imp::{is_default, make_default, refresh};
