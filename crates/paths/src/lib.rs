//! Path and file name helpers with no knowledge of books or devices, so any
//! crate can use them.

use std::path::Path;

/// Builds a SQLite `file:` URI for `path` with an optional query string (for
/// example `"immutable=1"`). Handles POSIX paths, Windows drive and verbatim
/// (`\\?\`, `\\?\UNC\`) paths, UNC paths, and URI-special characters (`%`, `?`,
/// `#`).
pub fn sqlite_file_uri(path: &Path, query: &str) -> String {
    sqlite_uri(path.to_string_lossy().as_ref(), query, cfg!(windows))
}

fn sqlite_uri(path: &str, query: &str, windows: bool) -> String {
    let normalized = if windows {
        let path = path.replace('\\', "/");
        let verbatim = path.strip_prefix("//?/");
        let path = verbatim.unwrap_or(&path);
        if verbatim.is_some()
            && let Some((prefix, share)) = path.split_once('/')
            && prefix.eq_ignore_ascii_case("UNC")
        {
            format!("//{share}")
        } else if path.as_bytes().get(1..3) == Some(b":/")
            && path.as_bytes()[0].is_ascii_alphabetic()
        {
            format!("/{path}")
        } else {
            path.to_owned()
        }
    } else {
        path.to_owned()
    };

    let mut encoded = String::with_capacity(normalized.len());
    for ch in normalized.chars() {
        match ch {
            '%' => encoded.push_str("%25"),
            '?' => encoded.push_str("%3f"),
            '#' => encoded.push_str("%23"),
            _ => encoded.push(ch),
        }
    }

    // Encode an empty authority even for a UNC path. SQLite otherwise
    // interprets the server name as an authority and rejects it.
    let prefix = if encoded.starts_with('/') {
        "file://"
    } else {
        "file:"
    };

    if query.is_empty() {
        format!("{prefix}{encoded}")
    } else {
        format!("{prefix}{encoded}?{query}")
    }
}

/// Whether `name` is a Windows reserved device name (`CON`, `PRN`, `AUX`,
/// `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`), ignoring extensions, case, and
/// trailing spaces or dots.
pub fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches([' ', '.']);
    match stem.len() {
        3 => {
            stem.eq_ignore_ascii_case("CON")
                || stem.eq_ignore_ascii_case("PRN")
                || stem.eq_ignore_ascii_case("AUX")
                || stem.eq_ignore_ascii_case("NUL")
        }
        4 => {
            let bytes = stem.as_bytes();
            let prefix = &bytes[..3];
            let digit = bytes[3];
            (prefix.eq_ignore_ascii_case(b"COM") || prefix.eq_ignore_ascii_case(b"LPT"))
                && (b'1'..=b'9').contains(&digit)
        }
        _ => false,
    }
}

/// Adds `_` after a Windows reserved device name's stem, so `CON` becomes
/// `CON_` and `nul.cbz` becomes `nul_.cbz`. Other names are left alone.
pub fn avoid_windows_reserved_name(name: &mut String) {
    if is_windows_reserved_name(name) {
        match name.find('.') {
            Some(dot) => name.insert(dot, '_'),
            None => name.push('_'),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn sqlite_uri_preserves_posix_paths_and_escapes_query_delimiters() {
        assert_eq!(
            sqlite_file_uri(Path::new(r"/tmp/a\b?c#d%e.sqlite"), "immutable=1"),
            r"file:///tmp/a\b%3fc%23d%25e.sqlite?immutable=1"
        );
        assert_eq!(
            sqlite_file_uri(Path::new("relative/db.sqlite"), ""),
            "file:relative/db.sqlite"
        );
    }

    #[test]
    fn sqlite_uri_uses_empty_authority_on_windows() {
        for (path, expected) in [
            (r"C:\Users\me\a.sqlite", "file:///C:/Users/me/a.sqlite"),
            (r"UNC\relative.sqlite", "file:UNC/relative.sqlite"),
            (r"\\?\C:\Users\me\a.sqlite", "file:///C:/Users/me/a.sqlite"),
            (r"\\server\share\a.sqlite", "file:////server/share/a.sqlite"),
            (
                r"\\?\UNC\server\share\a.sqlite",
                "file:////server/share/a.sqlite",
            ),
        ] {
            assert_eq!(sqlite_uri(path, "", true), expected);
        }
    }

    #[test]
    fn detects_windows_reserved_device_names() {
        for name in [
            "CON",
            "con",
            "Prn.txt",
            "AUX.kepub.epub",
            "nul   ",
            "NUL .epub",
            "COM1",
            "com9.azw3",
            "LPT1",
            "lpt9.cbz",
        ] {
            assert!(is_windows_reserved_name(name), "expected reserved: {name}");
        }
        for name in [
            "",
            ".",
            "CON_",
            "CONSOLE",
            "COM0",
            "COM10",
            "LPT0",
            "LPT10",
            "book.epub",
            "my_con.epub",
        ] {
            assert!(!is_windows_reserved_name(name), "expected safe: {name}");
        }
    }
}
