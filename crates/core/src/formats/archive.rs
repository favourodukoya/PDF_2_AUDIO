use std::{
    borrow::Cow,
    io::{Cursor, Read},
};

use zip::{ZipArchive, result::ZipError};

use crate::{error::IngestError, limits::Limits};

/// Entries this small are allowed any compression ratio, because short repetitive files
/// legitimately shrink to almost nothing.
const ALWAYS_ALLOWED_BYTES: u64 = 1024 * 1024;

/// Reads a zip file without trusting anything it says about its own size.
pub struct Archive<'a> {
    zip: ZipArchive<Cursor<&'a [u8]>>,
    /// Size of the whole file, which no entry can exceed whatever it claims.
    file_size: u64,
    max_ratio: u64,
    remaining_bytes: u64,
}

impl<'a> Archive<'a> {
    pub fn open(bytes: &'a [u8], limits: &Limits) -> Result<Self, IngestError> {
        let zip = ZipArchive::new(Cursor::new(bytes)).map_err(damaged)?;
        if zip.len() > limits.max_archive_entries {
            return Err(IngestError::ZipBomb);
        }
        Ok(Self {
            zip,
            file_size: bytes.len() as u64,
            max_ratio: limits.max_compression_ratio,
            remaining_bytes: limits.max_unpacked_bytes,
        })
    }

    /// Finds the first file whose path satisfies `matches`.
    pub fn find(&self, matches: impl Fn(&str) -> bool) -> Option<String> {
        self.zip
            .file_names()
            .flatten()
            .find(|path| matches(path))
            .map(Cow::into_owned)
    }

    /// Unpacks one entry, or returns `None` if the archive doesn't have it.
    pub fn read(&mut self, path: &str) -> Result<Option<Vec<u8>>, IngestError> {
        let entry = match self.zip.by_name(path) {
            Ok(entry) => entry,
            Err(ZipError::FileNotFound) => return Ok(None),
            Err(error) => return Err(damaged(error)),
        };
        let allowed = entry
            .compressed_size()
            .min(self.file_size)
            .saturating_mul(self.max_ratio)
            .max(ALWAYS_ALLOWED_BYTES)
            .min(self.remaining_bytes);

        // One byte past the limit is enough to know the entry breaks it.
        let mut body = Vec::new();
        entry
            .take(allowed + 1)
            .read_to_end(&mut body)
            .map_err(damaged)?;
        let size = body.len() as u64;
        if size > allowed {
            return Err(IngestError::ZipBomb);
        }
        self.remaining_bytes -= size;
        Ok(Some(body))
    }
}

fn damaged(error: impl std::fmt::Display) -> IngestError {
    IngestError::Malformed(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in entries {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(body).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn reads_entries_back_exactly() {
        let bytes = zip_of(&[("a.txt", b"hello"), ("dir/b.txt", b"world")]);
        let mut archive = Archive::open(&bytes, &Limits::default()).unwrap();
        assert_eq!(archive.read("a.txt"), Ok(Some(b"hello".to_vec())));
        assert_eq!(archive.read("dir/b.txt"), Ok(Some(b"world".to_vec())));
        assert_eq!(archive.read("missing.txt"), Ok(None));
    }

    #[test]
    fn stops_unpacking_an_entry_that_expands_too_much() {
        let bytes = zip_of(&[("bomb", &vec![0; 10 * 1024 * 1024])]);
        let mut archive = Archive::open(&bytes, &Limits::default()).unwrap();
        assert_eq!(archive.read("bomb"), Err(IngestError::ZipBomb));
    }

    /// The size limit depends on the compressed size, which the file itself declares.
    #[test]
    fn does_not_believe_an_inflated_compressed_size() {
        let mut bytes = zip_of(&[("bomb", &vec![0; 30 * 1024 * 1024])]);
        let directory = bytes.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
        bytes[directory + 20..directory + 24].copy_from_slice(&50_000_000u32.to_le_bytes());
        let read = Archive::open(&bytes, &Limits::default()).and_then(|mut a| a.read("bomb"));
        assert_eq!(read, Err(IngestError::ZipBomb));
    }

    #[test]
    fn allows_small_repetitive_entries() {
        let body = vec![b' '; 500_000];
        let bytes = zip_of(&[("spaces", &body)]);
        let mut archive = Archive::open(&bytes, &Limits::default()).unwrap();
        assert_eq!(archive.read("spaces"), Ok(Some(body)));
    }

    #[test]
    fn limits_the_total_across_entries_and_repeated_reads() {
        let limits = Limits {
            max_unpacked_bytes: 10,
            ..Limits::default()
        };
        let bytes = zip_of(&[("a", b"123456"), ("b", b"1234"), ("c", b"1")]);
        let mut archive = Archive::open(&bytes, &limits).unwrap();
        assert!(archive.read("a").is_ok());
        assert!(archive.read("b").is_ok());
        assert_eq!(archive.read("c"), Err(IngestError::ZipBomb));
        assert_eq!(archive.read("a"), Err(IngestError::ZipBomb));
    }

    #[test]
    fn rejects_an_archive_with_too_many_entries() {
        let limits = Limits {
            max_archive_entries: 2,
            ..Limits::default()
        };
        let two = zip_of(&[("a", b""), ("b", b"")]);
        let three = zip_of(&[("a", b""), ("b", b""), ("c", b"")]);
        assert!(Archive::open(&two, &limits).is_ok());
        assert!(matches!(
            Archive::open(&three, &limits),
            Err(IngestError::ZipBomb)
        ));
    }

    #[test]
    fn reports_corrupted_entries() {
        let mut bytes = zip_of(&[("a", b"some text that is long enough to damage")]);
        for byte in &mut bytes[35..45] {
            *byte ^= 0xFF;
        }
        let mut archive = Archive::open(&bytes, &Limits::default()).unwrap();
        assert!(matches!(archive.read("a"), Err(IngestError::Malformed(_))));
    }
}
