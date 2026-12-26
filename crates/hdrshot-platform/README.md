# hdrshot-platform

The desktop parts of [hdrshot](https://github.com/snaketech-tu/hdrshot), an
HDR image tool, built on [hdrshot-core](https://crates.io/crates/hdrshot-core)'s
conversion:

- HDR screenshots on Windows, captured with DXGI Desktop Duplication in
  scRGB half floats and saved losslessly as JPEG XR, with a global shortcut,
  a region picker and a controller button.
- A full-screen HDR viewer that shows images with the brightness the file
  holds: Direct3D 11 in scRGB on Windows, Metal with EDR on macOS. It
  includes a crop view.
- Watching folders for new images to convert.

These parts are what the desktop app and the `hdrshot` command line share.
On other systems the screenshot and viewer functions report that they are
not available.

Licensed under Apache-2.0.
