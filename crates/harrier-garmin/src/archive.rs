//! Original files arrive zipped: a FIT file from a watch, or the GPX or
//! TCX file an activity was uploaded as.

use std::io::{Cursor, Read};

use crate::{Error, Result};

/// The files in a download: each file in a zip, or the download itself
/// when it is not one. Folders and empty files are left out.
pub fn unpack(bytes: Vec<u8>) -> Result<Vec<(String, Vec<u8>)>> {
    if !bytes.starts_with(b"PK\x03\x04") {
        return Ok(vec![("activity".into(), bytes)]);
    }
    let bad = |e: &dyn std::fmt::Display| Error::Unexpected {
        what: "an original file download".into(),
        detail: e.to_string(),
    };
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| bad(&e))?;
    let mut files = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| bad(&e))?;
        if entry.is_dir() {
            continue;
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data).map_err(|e| bad(&e))?;
        if !data.is_empty() {
            files.push((entry.name().to_string(), data));
        }
    }
    Ok(files)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    /// A zip of these files, compressed.
    pub fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut out);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for (name, data) in files {
                zip.start_file(*name, options).unwrap();
                zip.write_all(data).unwrap();
            }
            zip.add_directory("empty/", options).unwrap();
            zip.finish().unwrap();
        }
        out.into_inner()
    }

    #[test]
    fn unzips_downloads_and_passes_other_files_through() {
        let zip = zipped(&[("123_ACTIVITY.fit", b"fit bytes"), ("blank.txt", b"")]);
        assert_eq!(
            unpack(zip).unwrap(),
            vec![("123_ACTIVITY.fit".to_string(), b"fit bytes".to_vec())]
        );
        assert_eq!(
            unpack(b"<gpx/>".to_vec()).unwrap(),
            vec![("activity".to_string(), b"<gpx/>".to_vec())]
        );
        assert!(unpack(b"PK\x03\x04broken".to_vec()).is_err());
    }
}
