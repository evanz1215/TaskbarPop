//! 送給常駐程式或設定視窗的要求，以及它們的名稱。

use std::path::Path;

use crate::paths;

/// .NET 的時間單位：從西元 1 年開始，每 100 奈秒一格。要求的格式和 1.3.0 相同，更新時新舊兩版才能溝通。
pub type Ticks = i64;
const MAX_TICKS: Ticks = 3_155_378_975_999_999_999;

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// started 是使用者點擊後程序建立的時間，用來量反應時間。
    Group { id: String, started: Ticks },
    /// 打開設定視窗並選到這個群組；已經開著時帶到最前面。
    Settings(Option<String>),
    Exit,
    /// 檢查有沒有新版。這個和下面兩個由設定視窗送給常駐程式，結果寫在狀態檔。
    CheckUpdate,
    /// 還沒下載就先下載，好了馬上安裝。
    UpdateNow,
    CancelUpdate,
    /// groups.json 或自訂圖示的檔案改過了：重新讀取，快捷鍵也重新註冊；記住的圖示與身分一律忘掉，不管 groups.json 有沒有變。
    /// 由設定視窗送給常駐程式。
    Refresh,
}

impl Request {
    pub fn encode(&self) -> String {
        match self {
            Request::Group { id, started } => format!("group\t{started}\t{id}"),
            Request::Settings(id) => format!("settings\t{}", id.as_deref().unwrap_or_default()),
            Request::Exit => "exit".into(),
            Request::CheckUpdate => "check-update".into(),
            Request::UpdateNow => "update-now".into(),
            Request::CancelUpdate => "cancel-update".into(),
            Request::Refresh => "refresh".into(),
        }
    }

    /// 看不懂時是 None。
    pub fn decode(text: &str) -> Option<Self> {
        match text {
            "exit" => return Some(Request::Exit),
            "check-update" => return Some(Request::CheckUpdate),
            "update-now" => return Some(Request::UpdateNow),
            "cancel-update" => return Some(Request::CancelUpdate),
            "refresh" => return Some(Request::Refresh),
            _ => {}
        }
        let (kind, rest) = text.split_once('\t')?;
        match kind {
            "settings" => Some(Request::Settings((!rest.is_empty()).then(|| rest.into()))),
            "group" => {
                let (ticks, id) = rest.split_once('\t')?;
                let digits = !ticks.is_empty() && ticks.bytes().all(|b| b.is_ascii_digit());
                let started = ticks.parse().ok().filter(|&t| digits && t <= MAX_TICKS)?;
                (!id.is_empty()).then(|| Request::Group { id: id.into(), started })
            }
            _ => None,
        }
    }
}

/// 同一個使用者、同一個資料夾只有一份常駐程式與一份設定視窗；資料夾不同就互不相干。
#[derive(Clone, Debug, PartialEq)]
pub struct InstanceNames {
    pub pipe: String,
    pub mutex: String,
}

pub const RESIDENT: &str = "TaskbarPop";
pub const SETTINGS: &str = "TaskbarPop.Settings";

impl InstanceNames {
    pub fn new(user: &str, home: &Path, program: &str) -> Self {
        let folder = paths::absolute(home).to_string_lossy().trim_end_matches('\\').to_uppercase();
        let name = format!("{program}-{user}-{:016x}", hash(&folder));
        Self { mutex: format!(r"Local\{name}"), pipe: name }
    }
}

// FNV-1a：只用來區分資料夾，和 1.3.0 算出一樣的名稱。
fn hash(text: &str) -> u64 {
    text.encode_utf16().fold(14695981039346656037, |hash, c| (hash ^ c as u64).wrapping_mul(1099511628211))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_survive_the_trip() {
        for request in [
            Request::Group { id: "群組\ta b".into(), started: 639000000000000000 },
            Request::Settings(Some("dev".into())),
            Request::Settings(None),
            Request::Exit,
            Request::CheckUpdate,
            Request::UpdateNow,
            Request::CancelUpdate,
        ] {
            assert_eq!(Request::decode(&request.encode()), Some(request));
        }
    }

    #[test]
    fn every_request_keeps_its_exact_text() {
        for (request, text) in [
            (Request::Group { id: "dev".into(), started: 639000000000000000 }, "group\t639000000000000000\tdev"),
            (Request::Settings(Some("dev".into())), "settings\tdev"),
            (Request::Settings(None), "settings\t"),
            (Request::Exit, "exit"),
            (Request::CheckUpdate, "check-update"),
            (Request::UpdateNow, "update-now"),
            (Request::CancelUpdate, "cancel-update"),
            (Request::Refresh, "refresh"),
        ] {
            assert_eq!(request.encode(), text);
            assert_eq!(Request::decode(text), Some(request));
        }
        for text in ["Refresh", "refresh\t", " refresh"] {
            assert_eq!(Request::decode(text), None, "{text:?}");
        }
    }

    #[test]
    fn unreadable_requests_are_ignored() {
        for text in ["", "hello", "update-now\t", "group\t12", "group\t12\t", "group\tx\tdev", "group\t+1\tdev", "group\t9223372036854775807\tdev"] {
            assert_eq!(Request::decode(text), None, "{text:?}");
        }
    }

    #[test]
    fn same_user_and_folder_share_one_name() {
        let names = |user, home: &str, program| InstanceNames::new(user, Path::new(home), program);
        let own = names("S-1-5-21-7", r"C:\Users\me\.taskbarpop", RESIDENT);
        assert!(own.pipe.starts_with("TaskbarPop-S-1-5-21-7-") && own.pipe.len() == 22 + 16);
        assert_eq!(own.mutex, format!(r"Local\{}", own.pipe));
        assert_eq!(own, names("S-1-5-21-7", r"c:\users\ME\x\..\.taskbarpop\", RESIDENT));
        assert_ne!(own, names("S-1-5-21-7", r"C:\Users\me\.taskbarpop", SETTINGS));
        assert_ne!(own, names("S-1-5-21-7", r"C:\b", RESIDENT));
        assert_ne!(own, names("S-1-5-21-8", r"C:\Users\me\.taskbarpop", RESIDENT));
    }
}
