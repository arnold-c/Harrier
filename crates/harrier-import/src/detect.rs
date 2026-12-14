//! Format detection from content, not file extension.

use std::borrow::Cow;
use std::io::Read;

/// A file format the importer understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Fit,
    Gpx,
    Tcx,
    Liftosaur,
    LiftosaurJson,
    OpenGym,
    OpenGymBackup,
    GoldenCheetah,
}

impl Format {
    pub fn source(self) -> harrier_core::SourceFormat {
        match self {
            Format::Fit => harrier_core::SourceFormat::Fit,
            Format::Gpx => harrier_core::SourceFormat::Gpx,
            Format::Tcx => harrier_core::SourceFormat::Tcx,
            Format::Liftosaur | Format::LiftosaurJson => harrier_core::SourceFormat::Liftosaur,
            Format::OpenGym | Format::OpenGymBackup => harrier_core::SourceFormat::OpenGym,
            Format::GoldenCheetah => harrier_core::SourceFormat::GoldenCheetah,
        }
    }

    /// File extension used in the originals store.
    pub fn extension(self) -> &'static str {
        match self {
            Format::LiftosaurJson | Format::OpenGymBackup => "json",
            other => other.source().extension(),
        }
    }
}

/// Returns the format of already-unwrapped bytes, or `None`.
pub fn detect(bytes: &[u8]) -> Option<Format> {
    if bytes.len() >= 12 && &bytes[8..12] == b".FIT" {
        return Some(Format::Fit);
    }
    if crate::goldencheetah::looks_like(bytes) {
        return Some(Format::GoldenCheetah);
    }
    if crate::liftosaur::looks_like_csv(bytes) {
        return Some(Format::Liftosaur);
    }
    if crate::liftosaur::looks_like_json(bytes) {
        return Some(Format::LiftosaurJson);
    }
    if crate::opengym::looks_like_csv(bytes) {
        return Some(Format::OpenGym);
    }
    if crate::opengym::looks_like_backup(bytes) {
        return Some(Format::OpenGymBackup);
    }
    let head = bytes
        .iter()
        .skip_while(|b| b.is_ascii_whitespace() || **b == 0xEF || **b == 0xBB || **b == 0xBF);
    if head.clone().next() == Some(&b'<') {
        return match crate::xml::root_name(bytes)?.as_str() {
            "gpx" => Some(Format::Gpx),
            "TrainingCenterDatabase" => Some(Format::Tcx),
            _ => None,
        };
    }
    None
}

/// Decompresses gzip data (Strava bulk exports gzip each file); other data is
/// returned as is.
pub fn unwrap_gzip(bytes: &[u8]) -> std::io::Result<Cow<'_, [u8]>> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::MultiGzDecoder::new(bytes).read_to_end(&mut out)?;
        Ok(Cow::Owned(out))
    } else {
        Ok(Cow::Borrowed(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn detects_fit_magic() {
        let mut header = vec![14u8, 0x10, 0, 0, 0, 0, 0, 0];
        header.extend_from_slice(b".FIT");
        assert_eq!(detect(&header), Some(Format::Fit));
        assert_eq!(detect(b"hello world!"), None);
    }

    #[test]
    fn detects_xml_roots() {
        assert_eq!(
            detect(b"\xEF\xBB\xBF<?xml version='1.0'?>\n<gpx version='1.1'/>"),
            Some(Format::Gpx)
        );
        assert_eq!(
            detect(b"<TrainingCenterDatabase></TrainingCenterDatabase>"),
            Some(Format::Tcx)
        );
        assert_eq!(detect(b"<html></html>"), None);
    }

    #[test]
    fn unwraps_gzip() {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(b"payload").unwrap();
        let gz = enc.finish().unwrap();
        assert_eq!(&*unwrap_gzip(&gz).unwrap(), b"payload");
        assert_eq!(&*unwrap_gzip(b"plain").unwrap(), b"plain");
    }
}
