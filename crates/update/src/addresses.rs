//! 發布頁與檔案的網址。

use taskbarpop_shell::update_files::installer_name;

#[derive(Clone, Debug)]
pub struct Addresses {
    /// 發布頁的網址，結尾沒有斜線。
    pub releases: String,
    /// 只有測試版可以用 http。
    pub allow_http: bool,
}

impl Addresses {
    pub fn official() -> Self {
        Self { releases: "https://github.com/evanz1215/TaskbarPop/releases".into(), allow_http: false }
    }

    pub fn manifest(&self) -> String {
        format!("{}/latest/download/TaskbarPop-update.json", self.releases)
    }

    pub fn installer(&self, version: &str) -> String {
        format!("{}/download/v{version}/{}", self.releases, installer_name(version))
    }

    /// 手動下載用的頁面。
    pub fn latest_page(&self) -> String {
        format!("{}/latest", self.releases)
    }

    /// 這一版的更新內容。
    pub fn notes_page(&self, version: &str) -> String {
        format!("{}/tag/v{version}", self.releases)
    }

    pub fn accepts(&self, address: &str) -> bool {
        let scheme = address.split_once("://").map(|(scheme, _)| scheme.to_ascii_lowercase());
        scheme.is_some_and(|scheme| scheme == "https" || (self.allow_http && scheme == "http"))
    }
}

/// 伺服器要求轉到 location，它可以是相對的。
pub fn join(address: &str, location: &str) -> String {
    if location.contains("://") {
        return location.to_string();
    }
    let (scheme, rest) = address.split_once("://").unwrap_or(("https", address));
    if let Some(rest) = location.strip_prefix("//") {
        return format!("{scheme}://{rest}");
    }
    let host = rest.split(['/', '?']).next().unwrap_or(rest);
    if location.starts_with('/') {
        return format!("{scheme}://{host}{location}");
    }
    let path = rest.split('?').next().unwrap_or(rest);
    let folder = path.rfind('/').map_or(host, |at| &path[..at]);
    format!("{scheme}://{folder}/{location}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_on_the_release_page() {
        let official = Addresses::official();
        assert_eq!(official.manifest(), "https://github.com/evanz1215/TaskbarPop/releases/latest/download/TaskbarPop-update.json");
        assert_eq!(official.installer("1.1.0"), "https://github.com/evanz1215/TaskbarPop/releases/download/v1.1.0/TaskbarPop-Setup-1.1.0.exe");
        assert_eq!(official.latest_page(), "https://github.com/evanz1215/TaskbarPop/releases/latest");
        assert_eq!(official.notes_page("1.1.0"), "https://github.com/evanz1215/TaskbarPop/releases/tag/v1.1.0");
    }

    #[test]
    fn redirects_can_be_relative() {
        let from = "https://a.test/b/c?d=/e";
        for (location, expected) in [
            ("http://x.test/y", "http://x.test/y"),
            ("//x.test/y", "https://x.test/y"),
            ("/y?z", "https://a.test/y?z"),
            ("y", "https://a.test/b/y"),
        ] {
            assert_eq!(join(from, location), expected);
        }
        assert_eq!(join("https://a.test", "y"), "https://a.test/y");
    }
}
