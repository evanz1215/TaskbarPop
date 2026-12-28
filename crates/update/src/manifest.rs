//! 發布時和安裝檔放在一起的小檔。簽章對了才能相信裡面的內容。

use taskbarpop_core::json::{self, Value};
use taskbarpop_core::version;

use crate::Problem;
use crate::crypto::{self, PublicKey};

pub const MAX_BYTES: usize = 64 * 1024;
const INSTALLER_SIZE: std::ops::RangeInclusive<u64> = 1024 * 1024..=300 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub version: String,
    pub size: u64,
    pub sha256: String,
    pub signature: String,
}

/// 程式內嵌的公鑰。
pub fn public_key() -> PublicKey {
    #[cfg(feature = "update-test")]
    let pem = option_env!("TASKBARPOP_UPDATE_KEY").unwrap_or(include_str!("../update-key.pub"));
    #[cfg(not(feature = "update-test"))]
    let pem = include_str!("../update-key.pub");
    PublicKey::read(pem).expect("建置時就放好的公鑰")
}

impl Manifest {
    /// 格式不對時回 None，不檢查簽章。
    pub fn from_json(value: &Value) -> Option<Self> {
        let text = |name: &str| value.get(name)?.as_str().map(str::to_string);
        let Value::Number(size) = value.get("size")? else { return None };
        let manifest = Self { version: text("version")?, size: size.parse().ok()?, sha256: text("sha256")?, signature: text("signature")? };
        manifest.is_well_formed().then_some(manifest)
    }

    pub fn to_json(&self) -> Value {
        let texts = [("version", &self.version), ("sha256", &self.sha256), ("signature", &self.signature)];
        let mut members: Vec<_> = texts.map(|(name, text)| (Some(name.to_string()), Value::text(text))).into();
        members.insert(1, (Some("size".to_string()), Value::Number(self.size.to_string())));
        Value::Object(members)
    }

    pub fn read(content: &[u8], key: &PublicKey) -> Result<Self, Problem> {
        let text = std::str::from_utf8(content).ok().map(|text| text.trim_start_matches('\u{FEFF}'));
        let manifest = text.and_then(|text| Self::from_json(&json::parse(text).ok()?));
        let manifest = manifest.ok_or_else(|| Problem::Invalid("The update manifest is not valid.".into()))?;
        if manifest.is_signed(key) { Ok(manifest) } else { Err(Problem::Invalid("The signature of the update manifest is not valid.".into())) }
    }

    fn is_well_formed(&self) -> bool {
        version::is_valid(&self.version)
            && INSTALLER_SIZE.contains(&self.size)
            && self.sha256.len() == 64
            && self.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            && crypto::from_base64(&self.signature).is_some()
    }

    pub fn is_signed(&self, key: &PublicKey) -> bool {
        self.is_well_formed()
            && crypto::from_base64(&self.signature).is_some_and(|signature| key.verifies(self.signed_text().as_bytes(), &signature))
    }

    /// 安裝檔的大小與內容都和小檔寫的相同。
    pub fn matches(&self, size: u64, hash: &[u8]) -> bool {
        size == self.size && crypto::to_hex(hash) == self.sha256
    }

    // 和 scripts/sign-update.ps1 簽的內容一字不差。
    pub fn signed_text(&self) -> String {
        format!("TaskbarPop-update-v1\n{}\n{}\n{}", self.version, self.size, self.sha256)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Key;

    const INVALID: &str = "The update manifest is not valid.";
    const UNSIGNED: &str = "The signature of the update manifest is not valid.";

    fn problem(text: &str, key: &Key) -> String {
        Manifest::read(text.as_bytes(), &key.public).unwrap_err().to_string()
    }

    /// 真的發布過的那一份，由 .NET 版的簽章腳本產生。
    #[test]
    fn released_manifest_is_accepted_with_the_embedded_key() {
        let content = include_bytes!("../tests/update-1.3.0.json");
        let manifest = Manifest::read(content, &public_key()).unwrap();
        assert_eq!(manifest.version, "1.3.0");
        assert_eq!(Manifest::from_json(&json::parse(&manifest.to_json().to_compact()).unwrap()), Some(manifest));
        assert_eq!(problem(std::str::from_utf8(content).unwrap(), &Key::new()), UNSIGNED);
    }

    #[test]
    fn changing_any_character_is_rejected() {
        let key = Key::new();
        let good = key.sign("1.1.0", 47_163_960, &"3b".repeat(32));
        let change = |text: &str, i: usize| format!("{}{}{}", &text[..i], if &text[i..=i] == "2" { "3" } else { "2" }, &text[i + 1..]);
        let size = good.size.to_string();
        let versions = [0, 2, 4].map(|i| Manifest { version: change("1.1.0", i), ..good.clone() }).into_iter();
        let sizes = (0..size.len()).map(|i| Manifest { size: change(&size, i).parse().unwrap(), ..good.clone() });
        let hashes = (0..64).map(|i| Manifest { sha256: change(&good.sha256, i), ..good.clone() });
        for bad in versions.chain(sizes).chain(hashes) {
            assert_eq!(problem(&bad.to_json().to_compact(), &key), UNSIGNED);
        }
        assert!(good.is_signed(&key.public));
    }

    #[test]
    fn missing_or_wrong_fields_are_rejected() {
        let key = Key::new();
        let json = key.sign("1.1.0", 1048576, &"a".repeat(64)).to_json().to_compact();
        for (old, new) in [
            (r#""version":"1.1.0","#, ""),
            (r#""size":1048576,"#, ""),
            (r#""sha256""#, r#""sha""#),
            (r#""signature""#, r#""sign""#),
            (r#""1.1.0""#, "null"),
            ("1048576", r#""1048576""#),
            ("{", "["),
            ("{", ""),
        ] {
            assert!(json.contains(old));
            assert_eq!(problem(&json.replace(old, new), &key), INVALID);
        }
    }

    #[test]
    fn size_and_version_have_to_be_reasonable_even_when_signed() {
        let key = Key::new();
        for (version, size, accepted) in [
            ("1.1.0", 1024 * 1024, true),
            ("1.1.0", 1024 * 1024 - 1, false),
            ("1.1.0", 300 * 1024 * 1024, true),
            ("1.1.0", 300 * 1024 * 1024 + 1, false),
            ("1.1", 1024 * 1024, false),
            (r"1.1.0\..\x", 1024 * 1024, false),
        ] {
            let json = key.sign(version, size, &"a".repeat(64)).to_json().to_compact();
            assert_eq!(Manifest::read(json.as_bytes(), &key.public).is_ok(), accepted, "{version} {size}");
        }
    }
}
