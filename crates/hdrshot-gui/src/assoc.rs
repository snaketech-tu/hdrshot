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
//!
//! The Microsoft Store package declares all of this in its manifest
//! instead, as Windows keeps a package's registry writes to itself: the
//! types are registered as soon as it is installed, and the button only
//! opens Settings to pick the defaults.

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
    #[cfg_attr(target_os = "macos", allow(dead_code, reason = "not used on macOS"))]
    Done,
    /// The system's settings were opened for the user to confirm.
    #[cfg_attr(not(windows), allow(dead_code, reason = "only used on Windows"))]
    Confirm,
}

#[cfg(windows)]
mod imp {
    use std::io;

    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    use super::Outcome;

    const PROG_ID: &str = "hdrshot.jxr";
    const CLASSES: &str = r"Software\Classes";
    const CAPABILITIES: &str = r"Software\hdrshot\Capabilities";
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

    /// A file type hdrshot reads: its extension, hdrshot's file type for
    /// it, that type's name and hdrshot's role.
    type Type = (&'static str, &'static str, &'static str, Role);

    /// Every type hdrshot reads.
    const TYPES: [Type; 12] = [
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
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let ours = |id: &str| match crate::msix::app_user_model_id() {
            // A package's file types get generated ids, whose key names
            // the app they belong to.
            Some(aumid) => user
                .open_subkey(format!(r"{CLASSES}\{id}\Application"))
                .and_then(|k| k.get_value::<String, _>("AppUserModelID"))
                .is_ok_and(|app| app == aumid),
            None => TYPES
                .iter()
                .any(|&(e, prog_id, ..)| e == ext && prog_id == id),
        };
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

    /// Points the types registered at this copy of the program, in case it
    /// was moved since. Only those: others, added in a later version, wait
    /// for the Settings button.
    pub fn refresh() {
        if crate::msix::packaged() {
            return;
        }
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let types = registered(|ext, prog_id| {
            user.open_subkey(format!(r"{CLASSES}\{ext}\OpenWithProgids"))
                .and_then(|k| k.get_raw_value(prog_id))
                .is_ok()
        });
        if !types.is_empty() {
            let _ = register(&types, false);
        }
    }

    /// The types hdrshot is registered for, as `has` says from an
    /// extension and hdrshot's file type for it.
    fn registered(has: impl Fn(&str, &str) -> bool) -> Vec<Type> {
        TYPES
            .into_iter()
            .filter(|&(ext, prog_id, ..)| has(ext, prog_id))
            .collect()
    }

    pub fn make_default() -> Result<Outcome, String> {
        // A package registered the types when it was installed.
        let page = if let Some(aumid) = crate::msix::app_user_model_id() {
            format!("ms-settings:defaultapps?registeredAUMID={aumid}")
        } else {
            register(&TYPES, true).map_err(|e| format!("Could not register hdrshot: {e}"))?;
            "ms-settings:defaultapps?registeredAppUser=hdrshot".to_owned()
        };
        if is_default() {
            return Ok(Outcome::Done);
        }
        // Windows 11 opens hdrshot's own page; Windows 10 the general one.
        std::process::Command::new("explorer")
            .arg(page)
            .spawn()
            .map_err(|e| format!("Could not open Settings: {e}"))?;
        Ok(Outcome::Confirm)
    }

    /// Registers hdrshot for `types`; with `widen`, also as the default of
    /// HDR-only types without one yet.
    fn register(types: &[Type], widen: bool) -> io::Result<()> {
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
        for &(ext, prog_id, name, role) in types {
            set_command(prog_id, name)?;
            let (key, _) = user.create_subkey(format!(r"{CLASSES}\{ext}"))?;
            key.create_subkey("OpenWithProgids")?
                .0
                .set_value(prog_id, &"")?;
            // Become the default where Windows hasn't recorded a choice yet.
            if widen && role == Role::Default && key.get_value::<String, _>("").is_err() {
                key.set_value("", &prog_id)?;
            }
        }

        // "Convert with hdrshot" in the right-click menu, which converts with
        // the saved settings. On Windows 11 it is under "Show more options".
        let convertible = types.iter().filter(|t| t.3 != Role::Everyday);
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
        for &(ext, prog_id, ..) in types {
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

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn refresh_keeps_to_the_types_registered() {
            // Registered by a version that knew only JPEG XR and OpenEXR.
            let types = registered(|ext, prog_id| {
                [
                    (".jxr", PROG_ID),
                    (".wdp", PROG_ID),
                    (".exr", "hdrshot.exr"),
                ]
                .contains(&(ext, prog_id))
            });
            let extensions: Vec<_> = types.iter().map(|t| t.0).collect();
            assert_eq!(extensions, [".jxr", ".wdp", ".exr"]);
            assert!(registered(|_, _| false).is_empty());
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use std::path::PathBuf;
    use std::process::Command;

    use super::Outcome;

    const DESKTOP_FILE: &str = "hdrshot.desktop";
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
            .all(|mime| default_app(mime).is_some_and(|app| app == DESKTOP_FILE))
    }

    /// Points the desktop file at this copy of the program, in case it
    /// was moved since, with the types it already lists: others, added in
    /// a later version, wait for the Settings button.
    pub fn refresh() {
        if let Some(old) = desktop_file().and_then(|p| std::fs::read_to_string(p).ok()) {
            let types = mime_types_in(&old).unwrap_or(MIME_TYPES).to_owned();
            let _ = write_desktop_file(&types);
        }
    }

    /// The types a desktop file lists.
    fn mime_types_in(entry: &str) -> Option<&str> {
        entry.lines().find_map(|l| l.strip_prefix("MimeType="))
    }

    pub fn make_default() -> Result<Outcome, String> {
        write_desktop_file(MIME_TYPES)
            .map_err(|e| format!("Could not install hdrshot.desktop: {e}"))?;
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

    fn write_desktop_file(mime_types: &str) -> std::io::Result<()> {
        let path = desktop_file().ok_or(std::io::ErrorKind::NotFound)?;
        let dir = path.parent().ok_or(std::io::ErrorKind::NotFound)?;
        let exe = std::env::current_exe()?;
        // Quoted as the Desktop Entry spec requires.
        let exe = exe
            .display()
            .to_string()
            .replace('\\', "\\\\\\\\")
            .replace('"', "\\\\\"")
            .replace('`', "\\\\`")
            .replace('$', "\\\\$")
            // A literal `%` is `%%`, or it reads as a field code like `%F`.
            .replace('%', "%%");
        // The icon goes where desktops look up `Icon=hdrshot`.
        if let Some(data) = data_home() {
            let icons = data.join("icons/hicolor/256x256/apps");
            std::fs::create_dir_all(&icons)?;
            std::fs::write(icons.join("hdrshot.png"), crate::ICON_PNG)?;
        }
        std::fs::create_dir_all(dir)?;
        std::fs::write(
            &path,
            format!(
                "[Desktop Entry]\n\
                 Type=Application\n\
                 Name=hdrshot\n\
                 Comment=HDR image tool\n\
                 Icon=hdrshot\n\
                 Exec=\"{exe}\" %F\n\
                 MimeType={mime_types}\n\
                 Categories=Graphics;\n\
                 Terminal=false\n"
            ),
        )?;
        let _ = Command::new("update-desktop-database").arg(dir).status();
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn refresh_keeps_to_the_types_listed() {
            let old = "[Desktop Entry]\nExec=\"/old/hdrshot\" %F\n\
                       MimeType=image/vnd.ms-photo;image/x-exr;\nTerminal=false\n";
            assert_eq!(mime_types_in(old), Some("image/vnd.ms-photo;image/x-exr;"));
            assert_eq!(mime_types_in("[Desktop Entry]\n"), None);
        }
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
