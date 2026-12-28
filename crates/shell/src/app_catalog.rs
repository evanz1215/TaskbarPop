//! 已安裝的 App。

use std::io;
use std::path::Path;

use taskbarpop_core::config::Item;
use taskbarpop_core::json::same_text;
use taskbarpop_core::paths;
use windows::Win32::Globalization::*;
use windows::Win32::UI::Shell::*;
use windows_core::{HSTRING, PCWSTR};

use crate::com::{take_text, to_io};
use crate::target::has_extension;

/// 列出已安裝的 App，依名稱排序，和 Get-StartApps 相同但少了說明文件、網址、解除安裝程式與 TaskbarPop 自己。
/// 請在 STA 執行緒呼叫，約需 0.3 秒。
pub fn list() -> io::Result<Vec<Item>> {
    let mut apps = Vec::new();
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(&HSTRING::from("shell:AppsFolder"), None).map_err(to_io)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems).map_err(to_io)?;
        loop {
            let mut found = [None];
            let mut count = 0;
            if items.Next(&mut found, Some(&mut count)).is_err() || count == 0 {
                break;
            }
            let Some(item) = found[0].take() else { break };
            let name = |kind| item.GetDisplayName(kind).ok().and_then(take_text);
            // 剛好在這時被移除的 App 讀不到名稱，略過它就好。
            if let (Some(app_id), Some(name)) = (name(SIGDN_PARENTRELATIVEPARSING), name(SIGDN_NORMALDISPLAY))
                && is_app(&app_id)
            {
                apps.push(Item::app(&name, &app_id));
            }
        }
    }
    apps.sort_by(|a, b| compare(&a.name, &b.name));
    Ok(apps)
}

/// 照使用者的語言排序。
pub fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    let (a, b): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
    let result = unsafe { CompareStringEx(PCWSTR::null(), COMPARE_STRING_FLAGS(0), &a, &b, None, None, None) };
    match result {
        CSTR_LESS_THAN => std::cmp::Ordering::Less,
        CSTR_GREATER_THAN => std::cmp::Ordering::Greater,
        _ => std::cmp::Ordering::Equal,
    }
}

/// 不是說明文件、網址或解除安裝程式，也不是 TaskbarPop 自己的群組。
fn is_app(app_id: &str) -> bool {
    let starts = |start: &str| app_id.get(..start.len()).is_some_and(|head| same_text(head, start));
    // 釘選過的群組在開始功能表有捷徑，不能出現在自己的清單裡；開發中的版本連正式版的也不列。
    let own = ["TaskbarPop.".to_string(), format!("{}.", paths::PROGRAM)];
    if own.iter().any(|own| starts(own))
        || starts("http://")
        || starts("https://")
        || ["chm", "txt", "htm", "html", "url", "pdf"].iter().any(|e| has_extension(app_id, e))
    {
        return false;
    }
    // uninst 也包含在 unins 裡。只看檔名，資料夾叫什麼都沒關係。
    let name = Path::new(app_id).file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    !name.contains("unins")
}

/// 圖示檔的內容換了但路徑沒變，要通知檔案總管與工作列重新讀取。
pub fn refresh_icons() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::in_sta;
    use taskbarpop_core::config::Target;

    #[test]
    fn documents_links_uninstallers_and_own_groups_are_hidden() {
        for app_id in [
            "https://gitforwindows.org/faq",
            "HTTP://example.com/",
            r"{6D809377-6AF0-444B-8957-A3773F02200E}\Internet Download Manager\idman.chm",
            r"C:\Tools\change-log.txt",
            r"C:\Tools\readme.HTM",
            r"C:\Tools\readme.html",
            r"C:\Tools\site.url",
            r"C:\Tools\manual.pdf",
            r"C:\Tools\unins000.exe",
            r"C:\Tools\LineUnInst.exe",
            r"C:\Tools\Uninstall.exe",
            "TaskbarPop.Group.browser",
            "TaskbarPop.Settings",
        ] {
            assert!(!is_app(app_id), "{app_id}");
        }
        for app_id in [
            "steam://rungameid/440",
            "Chrome",
            r"C:\Example Games\Example Client\Client.exe",
            "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
            r"C:\uninstallers\tool.exe",
        ] {
            assert!(is_app(app_id), "{app_id}");
        }
    }

    #[test]
    fn installed_apps_are_sorted() {
        let apps = in_sta(list).unwrap();
        let explorer: Vec<_> = apps.iter().filter(|a| a.target == Target::AppId("Microsoft.Windows.Explorer".into())).collect();
        assert_eq!(explorer.len(), 1);
        assert_ne!(explorer[0].name, "Microsoft.Windows.Explorer");
        assert!(apps.windows(2).all(|pair| compare(&pair[0].name, &pair[1].name).is_le()));
    }
}
