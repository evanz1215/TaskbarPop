//! 項目在 Shell 裡的名稱，取圖示、啟動與認出視窗共用。

use std::path::Path;

use taskbarpop_core::config::{Item, Target};
use taskbarpop_core::paths;

/// 路徑含空字元或太長時是 None，再查也不會有結果。
pub fn shell_name(item: &Item) -> Option<String> {
    let name = match &item.target {
        Target::AppId(id) => format!(r"shell:AppsFolder\{id}"),
        // 設定檔裡常會用 / 寫路徑來避開跳脫字元，但 Shell 只認得反斜線。
        Target::Path(path) if is_full_path(path) => paths::absolute(Path::new(path)).to_string_lossy().into_owned(),
        Target::Path(path) => path.clone(),
    };
    (!name.contains('\0') && name.encode_utf16().count() < 32_000).then_some(name)
}

fn is_full_path(path: &str) -> bool {
    let slash = |byte: Option<&u8>| matches!(byte, Some(b'\\' | b'/'));
    let bytes = path.as_bytes();
    match bytes {
        [drive, b':', ..] => drive.is_ascii_alphabetic() && slash(bytes.get(2)),
        _ => slash(bytes.first()) && slash(bytes.get(1)),
    }
}

/// 有協定名稱、而且不是檔案。只有一個字母的是磁碟機。
pub fn is_url(text: &str) -> bool {
    text.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
            && !scheme.eq_ignore_ascii_case("file")
    })
}

pub fn is_url_item(item: &Item) -> bool {
    matches!(&item.target, Target::Path(path) if is_url(path))
}

/// 不分大小寫；extension 不含前面的點。
pub fn has_extension(path: &str, extension: &str) -> bool {
    Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_target() {
        let name = |item: Item| shell_name(&item);
        assert_eq!(name(Item::app("a", "A!App")).unwrap(), r"shell:AppsFolder\A!App");
        assert_eq!(name(Item::path("a", "C:/X/../a.txt")).unwrap(), r"C:\a.txt");
        assert_eq!(name(Item::path("a", "https://example.com/a?b=c")).unwrap(), "https://example.com/a?b=c");
        assert_eq!(name(Item::path("a", "a\0b")), None);
        assert_eq!(name(Item::path("a", &format!(r"C:\{}.lnk", "a".repeat(40000)))), None);
    }

    #[test]
    fn urls_are_not_paths() {
        for url in ["https://example.com", "steam://rungameid/1", "mailto:a", "ms-settings:"] {
            assert!(is_url(url), "{url}");
        }
        for path in [r"C:\a.exe", "a.exe", "file:///C:/a.exe", r"\\server\a", "", ":a"] {
            assert!(!is_url(path), "{path}");
        }
    }
}
