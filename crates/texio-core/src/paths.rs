//! Conversions between file paths and the `file://` URLs QML dialogs hand out.

use std::path::{Path, PathBuf};

/// Accepts a plain path or a `file://` URL (as produced by QML `FileDialog`/`FolderDialog`).
pub fn from_qml(s: &str) -> PathBuf {
    let Some(rest) = s.strip_prefix("file://") else {
        return PathBuf::from(s);
    };
    // file:///C:/x on Windows → C:/x; file://host/share → //host/share
    let rest = if let Some(no_slash) = rest.strip_prefix('/') {
        let bytes = no_slash.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            no_slash.to_string()
        } else {
            format!("/{no_slash}")
        }
    } else {
        format!("//{rest}")
    };
    PathBuf::from(percent_decode(&rest))
}

/// `path`, with `.tex` added if the name has no ending.
pub fn with_tex_ending(path: &Path) -> PathBuf {
    match path.extension() {
        Some(_) => path.to_path_buf(),
        None => path.with_extension("tex"),
    }
}

/// The real path of a file that exists, as it is usually written. Windows answers with
/// `\\?\C:\…`; git, TeX and URLs cannot deal with that, and `/` separates nothing in it.
pub fn canonical(path: &Path) -> PathBuf {
    match path.canonicalize() {
        Ok(p) if cfg!(windows) => p.to_str().map(without_verbatim).unwrap_or(p.clone()),
        Ok(p) => p,
        Err(_) => path.to_path_buf(),
    }
}

fn without_verbatim(path: &str) -> PathBuf {
    if let Some(share) = path.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{share}"));
    }
    match path.strip_prefix(r"\\?\") {
        Some(plain) if plain.as_bytes().get(1) == Some(&b':') => PathBuf::from(plain),
        _ => PathBuf::from(path),
    }
}

/// A `file://` URL for `path`, for QML `source`/`currentFolder` properties.
pub fn to_url(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    if !s.starts_with('/') {
        out.push('/');
    }
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' | b':' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
        {
            let hex = |b: u8| (b as char).to_digit(16).unwrap() as u8;
            out.push(hex(bytes[i + 1]) * 16 + hex(bytes[i + 2]));
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_windows_paths_the_usual_way() {
        let plain = |s| without_verbatim(s).to_string_lossy().into_owned();
        assert_eq!(plain(r"\\?\C:\a b\x.tex"), r"C:\a b\x.tex");
        assert_eq!(plain(r"\\?\UNC\host\share\x"), r"\\host\share\x");
        assert_eq!(plain(r"\\?\Volume{1}\x"), r"\\?\Volume{1}\x");
        assert_eq!(plain(r"C:\x"), r"C:\x");
    }

    #[test]
    fn adds_a_missing_ending() {
        let with = |s| with_tex_ending(Path::new(s)).to_string_lossy().into_owned();
        assert_eq!(with("/a.b/intro"), "/a.b/intro.tex");
        assert_eq!(with("/a/refs.bib"), "/a/refs.bib");
        assert_eq!(with("/a/intro.tex"), "/a/intro.tex");
    }

    #[test]
    fn converts_urls_and_paths() {
        assert_eq!(from_qml("/home/a/b.tex"), PathBuf::from("/home/a/b.tex"));
        assert_eq!(
            from_qml("file:///home/a/My%20Thesis/%C3%BC.tex"),
            PathBuf::from("/home/a/My Thesis/ü.tex")
        );
        assert_eq!(
            from_qml("file:///C:/Users/x.tex"),
            PathBuf::from("C:/Users/x.tex")
        );
        assert_eq!(
            to_url(Path::new("/home/a/My Thesis/ü.tex")),
            "file:///home/a/My%20Thesis/%C3%BC.tex"
        );
        assert_eq!(
            from_qml(&to_url(Path::new("/x y/z"))),
            PathBuf::from("/x y/z")
        );
    }
}
