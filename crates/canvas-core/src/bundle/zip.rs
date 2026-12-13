//! Bounded in-memory zip reader and writer.

use std::collections::HashMap;
use std::io::{Cursor, Read, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::BUNDLE_EXTENSION;
use crate::error::{Error, Result};
use crate::values::SafeZipPath;

const MAX_BUNDLE_BYTES: usize = 64 * 1024 * 1024;
const MAX_ENTRY_BYTES: usize = 32 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 128 * 1024 * 1024;
const MAX_ENTRIES: usize = 2000;

/// Build an in-memory zip archive from `(name, bytes)` pairs.
///
/// # Errors
///
/// Returns [`Error::BadRequest`] if zip construction fails.
pub fn write_zip(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, data) in files {
            writer
                .start_file(name, opts)
                .map_err(|e| Error::bad_request(format!("zip write failed: {e}")))?;
            writer
                .write_all(data)
                .map_err(|e| Error::bad_request(format!("zip write failed: {e}")))?;
        }
        writer
            .finish()
            .map_err(|e| Error::bad_request(format!("zip finish failed: {e}")))?;
    }
    Ok(buf.into_inner())
}

/// Read all files from a zip archive into memory with strict safety and size bounds.
///
/// # Errors
///
/// Returns [`Error::PayloadTooLarge`] or [`Error::BadRequest`] on corrupt, unsafe, or oversized zips.
pub fn read_zip(bytes: &[u8]) -> Result<HashMap<String, Vec<u8>>> {
    if bytes.len() > MAX_BUNDLE_BYTES {
        return Err(Error::payload_too_large(format!(
            "bundle is larger than {} MB",
            MAX_BUNDLE_BYTES / 1024 / 1024
        )));
    }
    if bytes.len() < 22 {
        return Err(bad_bundle("too short to be a zip file"));
    }

    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| bad_bundle(&format!("no zip directory found: {e}")))?;

    if archive.len() > MAX_ENTRIES {
        return Err(Error::payload_too_large(format!(
            "bundle has more than {MAX_ENTRIES} files"
        )));
    }

    let mut files = HashMap::new();
    let mut total = 0_usize;

    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| bad_bundle(&format!("corrupt zip entry: {e}")))?;
        let raw_name = std::str::from_utf8(entry.name_raw())
            .map_err(|_| bad_bundle("a file name is not UTF-8"))?
            .to_owned();
        if entry.is_dir() || raw_name.ends_with('/') {
            continue;
        }
        let safe_name = SafeZipPath::parse(&raw_name)?.into_inner();
        if files.contains_key(&safe_name) {
            return Err(bad_bundle(&format!("\"{safe_name}\" appears twice")));
        }
        let declared_size = usize::try_from(entry.size()).unwrap_or(usize::MAX);
        if declared_size > MAX_ENTRY_BYTES {
            return Err(Error::payload_too_large(format!(
                "\"{safe_name}\" is larger than {} MB",
                MAX_ENTRY_BYTES / 1024 / 1024
            )));
        }

        let mut data = Vec::with_capacity(declared_size.min(1024 * 1024));
        let limit = u64::try_from(MAX_ENTRY_BYTES).unwrap_or(u64::MAX);
        entry
            .take(limit + 1)
            .read_to_end(&mut data)
            .map_err(|_| bad_bundle(&format!("\"{safe_name}\" could not be decompressed")))?;
        if data.len() > MAX_ENTRY_BYTES {
            return Err(Error::payload_too_large(format!(
                "\"{safe_name}\" is larger than {} MB",
                MAX_ENTRY_BYTES / 1024 / 1024
            )));
        }
        if data.len() != declared_size {
            return Err(bad_bundle(&format!(
                "\"{safe_name}\" is damaged (size mismatch)"
            )));
        }
        total = total.saturating_add(data.len());
        if total > MAX_TOTAL_BYTES {
            return Err(Error::payload_too_large(format!(
                "bundle unpacks to more than {} MB",
                MAX_TOTAL_BYTES / 1024 / 1024
            )));
        }
        files.insert(safe_name, data);
    }

    Ok(files)
}

pub(super) fn bad_bundle(msg: &str) -> Error {
    Error::bad_request(format!("not a valid {BUNDLE_EXTENSION} bundle: {msg}"))
}
