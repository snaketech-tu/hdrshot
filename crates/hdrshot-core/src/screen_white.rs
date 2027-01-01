//! The SDR white of the screen a screenshot was taken on, kept in
//! hdrshot's HDR files as an XMP property.
//!
//! With HDR on, Windows shows SDR content as bright as the **SDR content
//! brightness** slider says, and a screenshot holds that brightness. Only
//! with the slider's value can an SDR picture show the desktop as it
//! looked, so files carry it: a PNG converted from a screenshot, or a crop
//! of it, still tells once the JPEG XR file is gone.

/// The XMP namespace of hdrshot's own property, which is plain text near
/// the start of every format that carries it.
const NAMESPACE: &str = "https://github.com/snaketech-tu/hdrshot/ns/";

/// How far into a file [`read`] looks.
const HEAD: usize = 64 * 1024;

/// The property as attributes of an `rdf:Description`, in nits.
pub(crate) fn attributes(white: f32) -> String {
    format!("xmlns:hdrshot=\"{NAMESPACE}\"\n    hdrshot:SdrWhite=\"{white}\"")
}

/// The XMP of an HDR file: the toolkit name that
/// [`crate::input::is_scan_input`] looks for, and the screen's SDR white if
/// it is known.
pub(crate) fn xmp(white: Option<f32>) -> String {
    let property = white.map_or_default(|white| format!("\n    {}", attributes(white)));
    format!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="hdrshot">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""{property}/>
 </rdf:RDF>
</x:xmpmeta>"#
    )
}

/// [`xmp`] as the data of an AVIF Exif item: where the TIFF data starts,
/// which is right after that, then a TIFF header and a directory with just
/// the XMP tag. Given bare TIFF data, avif-serialize would store the item
/// in two pieces, and `FFmpeg` can't open such files.
pub(crate) fn exif(white: f32) -> Vec<u8> {
    const XMP_TAG: u16 = 700;
    const BYTE: u16 = 1;
    let xmp = xmp(Some(white));
    let mut tiff = b"\0\0\0\0II\x2a\0".to_vec();
    tiff.extend(8u32.to_le_bytes());
    tiff.extend(1u16.to_le_bytes());
    tiff.extend(XMP_TAG.to_le_bytes());
    tiff.extend(BYTE.to_le_bytes());
    tiff.extend((xmp.len() as u32).to_le_bytes());
    // The text follows the directory: header, count, entry, next offset.
    tiff.extend((8u32 + 2 + 12 + 4).to_le_bytes());
    tiff.extend(0u32.to_le_bytes());
    tiff.extend(xmp.as_bytes());
    tiff
}

/// Windows' name for the property in a JPEG XR file's metadata.
#[cfg(windows)]
pub(crate) fn wic_query() -> String {
    format!("/ifd/xmp/{{wstr={NAMESPACE}}}:SdrWhite")
}

/// The SDR white in nits that the file in `bytes` carries, if it does.
pub(crate) fn read(bytes: &[u8]) -> Option<f32> {
    let head = &bytes[..bytes.len().min(HEAD)];
    let namespace = NAMESPACE.as_bytes();
    let at = head.windows(namespace.len()).position(|w| w == namespace)?;
    let text = String::from_utf8_lossy(&head[at..]);
    // Written as an attribute here, `hdrshot:SdrWhite="240"`, and by
    // Windows as an element, `<prefix0:SdrWhite>240</prefix0:SdrWhite>`.
    let (_, value) = text.split_once(":SdrWhite")?;
    value
        .trim_start_matches(['=', '"', '\'', '>'])
        .split(['"', '\'', '<'])
        .next()?
        .trim()
        .parse()
        .ok()
        .filter(|white| (1.0..=10_000.0).contains(white))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_writes() {
        for white in [80.0, 203.5, 480.0] {
            assert_eq!(read(xmp(Some(white)).as_bytes()), Some(white));
            assert_eq!(read(&exif(white)), Some(white));
            assert!(exif(white).starts_with(b"\0\0\0\0II"));
        }
        assert_eq!(read(xmp(None).as_bytes()), None);
    }

    #[test]
    fn reads_what_windows_writes() {
        let element = |value: &str| {
            format!(
                "<rdf:Description xmlns:prefix0=\"{NAMESPACE}\">\
                 <prefix0:SdrWhite>{value}</prefix0:SdrWhite></rdf:Description>"
            )
        };
        assert_eq!(read(element("240").as_bytes()), Some(240.0));
        for bad in ["", "0", "-5", "NaN", "inf", "white"] {
            assert_eq!(read(element(bad).as_bytes()), None, "{bad}");
        }
    }
}
