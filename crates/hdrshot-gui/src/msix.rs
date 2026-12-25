//! Running from the Microsoft Store package (MSIX).
//!
//! The Store installs hdrshot into a read-only folder and updates it
//! itself, and Windows keeps the package's registry writes to itself. So a
//! packaged copy leaves updates to the Store, declares its file types, its
//! right-click entry and its start at sign-in in the package manifest
//! (`packaging/msix/AppxManifest.xml`), and turns the start at sign-in on
//! and off through the package's startup task.

/// The package manifest's startup task, which starts hdrshot in the tray
/// at sign-in.
#[cfg(windows)]
pub(crate) const STARTUP_TASK: &str = "hdrshot.startup";

/// The manifest's id of the desktop app.
#[cfg(windows)]
const APP_ID: &str = "hdrshot";

/// Where the Store lists and installs updates.
pub(crate) const STORE_UPDATES: &str = "ms-windows-store://downloadsandupdates";

/// Whether this copy runs from an installed package, such as the
/// Microsoft Store's.
pub(crate) fn packaged() -> bool {
    #[cfg(windows)]
    return family_name().is_some();
    #[cfg(not(windows))]
    false
}

/// The package family name, e.g. `SnakeTech.hdrshot_8wekyb3d8bbwe`, when
/// running from a package.
#[cfg(windows)]
pub(crate) fn family_name() -> Option<&'static str> {
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
    use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;

    static NAME: OnceLock<Option<String>> = OnceLock::new();
    NAME.get_or_init(|| {
        let mut len = 0u32;
        // SAFETY: a null buffer with a length of 0 only asks for the length.
        let first = unsafe { GetCurrentPackageFamilyName(&raw mut len, std::ptr::null_mut()) };
        // Unpackaged, this is APPMODEL_ERROR_NO_PACKAGE.
        if first != ERROR_INSUFFICIENT_BUFFER || len == 0 {
            return None;
        }
        let mut buffer = vec![0u16; len as usize];
        // SAFETY: the buffer holds `len` characters, as the call asked.
        let result = unsafe { GetCurrentPackageFamilyName(&raw mut len, buffer.as_mut_ptr()) };
        if result != ERROR_SUCCESS {
            return None;
        }
        // `len` counts the closing null.
        buffer.truncate((len as usize).saturating_sub(1));
        String::from_utf16(&buffer).ok()
    })
    .as_deref()
}

/// The app's id in Windows (AUMID), which Settings and the shell use to
/// name a packaged app.
#[cfg(windows)]
pub(crate) fn app_user_model_id() -> Option<String> {
    family_name().map(|family| format!("{family}!{APP_ID}"))
}

/// Whether Windows started this packaged copy at sign-in, through the
/// startup task, which can't pass `--tray`.
pub(crate) fn started_at_sign_in() -> bool {
    #[cfg(windows)]
    {
        use windows::ApplicationModel::Activation::ActivationKind;
        use windows::ApplicationModel::AppInstance;

        packaged()
            && AppInstance::GetActivatedEventArgs()
                .and_then(|args| args.Kind())
                .is_ok_and(|kind| kind == ActivationKind::StartupTask)
    }
    #[cfg(not(windows))]
    false
}

/// Turns the package's start at sign-in on or off.
#[cfg(windows)]
pub(crate) fn set_startup_task(on: bool) -> Result<(), String> {
    use windows::ApplicationModel::{StartupTask, StartupTaskState};
    use windows::core::HSTRING;

    let task = StartupTask::GetAsync(&HSTRING::from(STARTUP_TASK))
        .and_then(|op| op.join())
        .map_err(|e| e.message())?;
    if !on {
        return task.Disable().map_err(|e| e.message());
    }
    let state = task
        .RequestEnableAsync()
        .and_then(|op| op.join())
        .map_err(|e| e.message())?;
    match state {
        StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy => Ok(()),
        // Windows doesn't let an app undo the user's choice.
        StartupTaskState::DisabledByUser => Err("it is turned off in Task Manager, under \
             Startup apps; turn hdrshot on there"
            .to_owned()),
        StartupTaskState::DisabledByPolicy => Err("your organization turned it off".to_owned()),
        _ => Err("Windows didn't turn it on".to_owned()),
    }
}
