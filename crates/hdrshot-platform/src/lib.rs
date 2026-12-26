//! The desktop parts of hdrshot, built on [`hdrshot_core`]'s conversion:
//! - [`capture`]: HDR screenshots (Windows), with the shortcut, region
//!   picker, controller button and shutter sound.
//! - [`view`]: the full-screen HDR viewer (Windows and macOS), with its
//!   crop view; [`crop_frame`] is the crop frame's geometry, which the
//!   desktop app's own crop view shares.
//! - [`watch`]: watching folders for new images to convert.
//! - [`diagnostics`]: the details a bug report needs.
//!
//! The browser version has none of these, so it uses `hdrshot-core` alone.

pub mod capture;
pub mod crop_frame;
pub mod diagnostics;
pub mod view;
pub mod watch;
