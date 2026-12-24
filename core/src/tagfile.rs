//! The `.txt` beside each file: one line of comma-separated tags.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::{fs, io};

/// Longer than any real tag line, so opening a huge text file by accident stays cheap.
const MAX_BYTES: u64 = 1 << 20;

#[derive(Debug, Clone, PartialEq)]
pub enum TagFile {
    Missing,
    /// The tags, and the exact text they came from.
    Tags {
        tags: Vec<String>,
        text: String,
    },
    /// Something the user wrote that is not a tag line. Never overwritten.
    Notes,
}

impl TagFile {
    pub fn tags(&self) -> &[String] {
        match self {
            TagFile::Tags { tags, .. } => tags,
            _ => &[],
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            TagFile::Tags { text, .. } => Some(text),
            _ => None,
        }
    }
}

pub fn read(path: &Path) -> io::Result<TagFile> {
    let len = match fs::metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(TagFile::Missing),
        meta => meta?,
    };
    if !len.is_file() || len.len() > MAX_BYTES {
        return Ok(TagFile::Notes);
    }
    Ok(parse(fs::read(path)?))
}

pub fn parse(bytes: Vec<u8>) -> TagFile {
    let Ok(text) = String::from_utf8(bytes) else { return TagFile::Notes };
    let line = text.trim_start_matches('\u{feff}').trim();
    if line.contains(['\n', '\r', '\0']) {
        return TagFile::Notes;
    }
    TagFile::Tags { tags: split(line), text }
}

/// Splits on commas and line breaks, drops blanks and repeats, keeps the order.
pub fn split(text: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let tags = text.split([',', '\n', '\r']).map(str::trim).filter(|t| !t.is_empty());
    tags.map(|t| crate::text::unified(t).into_owned()).filter(|t| seen.insert(t.clone())).collect()
}

pub fn format(tags: &[String]) -> String {
    let sorted: BTreeSet<&str> = tags.iter().map(String::as_str).collect();
    sorted.into_iter().collect::<Vec<_>>().join(",")
}

/// `cat.jpg` -> `cat.txt`
pub fn path_for(file: &Path) -> PathBuf {
    let name = file.file_name().unwrap_or_default();
    let (stem, _) = split_name(name.as_encoded_bytes());
    let mut tag_name = name_from_bytes(stem);
    tag_name.push(".txt");
    file.with_file_name(tag_name)
}

/// Splits at the last dot, unless the name starts with it: `a.b.jpg` -> (`a.b`, `jpg`).
pub fn split_name(name: &[u8]) -> (&[u8], &[u8]) {
    match name.iter().rposition(|b| *b == b'.') {
        Some(dot) if dot > 0 => (&name[..dot], &name[dot + 1..]),
        _ => (name, &[]),
    }
}

/// Rebuilds a name from bytes that came from one, cut only next to ASCII characters.
pub fn name_from_bytes(bytes: &[u8]) -> std::ffi::OsString {
    // SAFETY: callers pass whole names or parts split at '.', which is a valid boundary for
    // `from_encoded_bytes_unchecked`. The bytes never leave this process.
    unsafe { std::ffi::OsStr::from_encoded_bytes_unchecked(bytes) }.to_owned()
}

/// Two names with the same key share one tag file. Windows and macOS ignore letter case.
pub fn stem_key(name: &[u8]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let (stem, _) = split_name(name);
    let mut hash = DefaultHasher::new();
    if cfg!(any(windows, target_os = "macos")) {
        String::from_utf8_lossy(stem).to_lowercase().hash(&mut hash);
    } else {
        stem.hash(&mut hash);
    }
    hash.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(s: &str) -> Vec<String> {
        parse(s.into()).tags().to_vec()
    }

    #[test]
    fn reads_what_the_old_app_and_other_tools_write() {
        assert_eq!(tags("dog,park,sunny"), ["dog", "park", "sunny"]);
        assert_eq!(tags("\u{feff}1girl, outdoors, , sky,sky \r\n"), ["1girl", "outdoors", "sky"]);
        assert!(tags("").is_empty());
        assert_eq!(tags("猫, か\u{3099}き,がき"), ["猫", "がき"], "the same tag, written on a Mac and on Windows");
    }

    #[test]
    fn treats_anything_else_as_notes() {
        assert_eq!(parse("My notes.\nSecond line".into()), TagFile::Notes);
        assert_eq!(parse(vec![0xff, 0xfe, 0x41, 0x00]), TagFile::Notes);
    }

    #[test]
    fn finds_the_tag_file() {
        for (file, tag) in [
            ("cat.jpg", "cat.txt"),
            ("a.b.jpg", "a.b.txt"),
            ("README", "README.txt"),
            (".env", ".env.txt"),
            ("قطة.jpg", "قطة.txt"),
        ] {
            assert_eq!(path_for(Path::new("dir").join(file).as_path()), Path::new("dir").join(tag));
        }
    }

    #[test]
    fn writes_sorted_and_without_repeats() {
        assert_eq!(format(&["b".into(), "a".into(), "b".into()]), "a,b");
    }
}
