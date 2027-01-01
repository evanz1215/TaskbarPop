//! 所有給人看的文字。內容在 locales 的 JSON 檔，少翻一句或寫錯由測試擋下。

use std::sync::RwLock;

use crate::language::{self, Language, LanguageChoice};
use crate::messages::Argument;
use crate::{paths, settings};

static CURRENT: RwLock<Option<Texts>> = RwLock::new(None);

/// 一種語言的所有句子。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Texts(pub Language);

impl Texts {
    /// 目前的語言，任何執行緒都可以用。第一次用到時才讀設定。
    pub fn current() -> Texts {
        if let Some(texts) = *CURRENT.read().unwrap() {
            return texts;
        }
        let texts = language::texts_for(read_choice().unwrap_or_default());
        *CURRENT.write().unwrap().get_or_insert(texts)
    }

    pub fn use_language(choice: LanguageChoice) {
        *CURRENT.write().unwrap() = Some(language::texts_for(choice));
    }

    /// 重讀設定再回傳目前的語言，背景程式要顯示文字前用。暫時讀不到時維持原本的語言。
    pub fn reload() -> Texts {
        if let Some(choice) = read_choice() {
            Texts::use_language(choice);
        }
        Texts::current()
    }

    /// count 決定用單數還是複數；不分的句子是 None。
    fn say(self, key: &str, arguments: &[Argument], count: Option<i32>) -> String {
        self.0.messages().say(key, arguments, count)
    }

    // 語言
    pub fn own_name(self) -> String {
        self.say("ownName", &[], None)
    }
    pub fn language_label(self) -> String {
        self.say("languageLabel", &[], None)
    }
    pub fn language_hint(self) -> String {
        self.say("languageHint", &[], None)
    }
    pub fn use_system_setting(self) -> String {
        self.say("useSystemSetting", &[], None)
    }

    // 設定視窗
    pub fn settings_title(self) -> String {
        self.say("settingsTitle", &[], None)
    }
    pub fn changes_apply_right_away(self) -> String {
        self.say("changesApplyRightAway", &[], None)
    }
    pub fn pages(self) -> String {
        self.say("pages", &[], None)
    }
    pub fn groups_page(self) -> String {
        self.say("groupsPage", &[], None)
    }
    pub fn appearance_page(self) -> String {
        self.say("appearancePage", &[], None)
    }
    pub fn general_page(self) -> String {
        self.say("generalPage", &[], None)
    }
    pub fn about_page(self) -> String {
        self.say("aboutPage", &[], None)
    }
    pub fn ok(self) -> String {
        self.say("ok", &[], None)
    }
    pub fn undo(self) -> String {
        self.say("undo", &[], None)
    }

    // 群組頁
    pub fn open_shortcuts_folder(self) -> String {
        self.say("openShortcutsFolder", &[], None)
    }
    pub fn groups_file_has_errors(self) -> String {
        self.say("groupsFileHasErrors", &[], None)
    }
    pub fn open_groups_file(self) -> String {
        self.say("openGroupsFile", &[], None)
    }
    pub fn new_group(self) -> String {
        self.say("newGroup", &[], None)
    }
    pub fn new_group_name(self) -> String {
        self.say("newGroupName", &[], None)
    }
    pub fn no_groups(self) -> String {
        self.say("noGroups", &[], None)
    }
    pub fn group_name(self) -> String {
        self.say("groupName", &[], None)
    }
    pub fn delete_group(self) -> String {
        self.say("deleteGroup", &[], None)
    }
    pub fn show_on_taskbar(self) -> String {
        self.say("showOnTaskbar", &[], None)
    }
    pub fn waiting_for_windows(self) -> String {
        self.say("waitingForWindows", &[], None)
    }
    pub fn add_an_app_first(self) -> String {
        self.say("addAnAppFirst", &[], None)
    }
    pub fn drag_to_reorder(self) -> String {
        self.say("dragToReorder", &[], None)
    }
    pub fn display_name(self) -> String {
        self.say("displayName", &[], None)
    }
    pub fn remove_from_group(self) -> String {
        self.say("removeFromGroup", &[], None)
    }
    pub fn empty_group_hint(self) -> String {
        self.say("emptyGroupHint", &[], None)
    }
    pub fn empty_group_note(self) -> String {
        self.say("emptyGroupNote", &[], None)
    }
    pub fn add_apps(self) -> String {
        self.say("addApps", &[], None)
    }
    pub fn browse_files(self) -> String {
        self.say("browseFiles", &[], None)
    }
    pub fn add_site(self) -> String {
        self.say("addSite", &[], None)
    }
    pub fn drop_to_add(self) -> String {
        self.say("dropToAdd", &[], None)
    }
    pub fn no_apps(self) -> String {
        self.say("noApps", &[], None)
    }
    pub fn already_in_group(self) -> String {
        self.say("alreadyInGroup", &[], None)
    }
    pub fn group_is_full(self, max: i32) -> String {
        self.say("groupIsFull", &[("max", &max)], None)
    }
    pub fn count_of_max(self, count: i32, max: i32) -> String {
        self.say("countOfMax", &[("count", &count), ("max", &max)], None)
    }
    pub fn shortcut_ready(self, group: &str) -> String {
        self.say("shortcutReady", &[("group", &group)], None)
    }
    pub fn name_too_long(self, max: i32) -> String {
        self.say("nameTooLong", &[("max", &max)], None)
    }
    pub fn app_count(self, count: i32) -> String {
        self.say("appCount", &[("count", &count)], Some(count))
    }
    pub fn reorder(self, app: &str) -> String {
        self.say("reorder", &[("app", &app)], None)
    }
    pub fn remove(self, app: &str) -> String {
        self.say("remove", &[("app", &app)], None)
    }
    pub fn always_run_app_as_admin(self, app: &str) -> String {
        self.say("alwaysRunAppAsAdmin", &[("app", &app)], None)
    }
    pub fn change_icon(self) -> String {
        self.say("changeIcon", &[], None)
    }
    pub fn change_group_icon(self) -> String {
        self.say("changeGroupIcon", &[], None)
    }
    pub fn change_icon_of(self, app: &str) -> String {
        self.say("changeIconOf", &[("app", &app)], None)
    }
    pub fn choose_image(self) -> String {
        self.say("chooseImage", &[], None)
    }
    pub fn restore_icon(self) -> String {
        self.say("restoreIcon", &[], None)
    }
    pub fn images_and_programs(self) -> String {
        self.say("imagesAndPrograms", &[], None)
    }
    pub fn icon_not_changed(self, file: &str) -> String {
        self.say("iconNotChanged", &[("file", &file)], None)
    }
    pub fn not_all_added(self, max: i32, left: i32) -> String {
        self.say("notAllAdded", &[("max", &max), ("left", &left)], Some(left))
    }
    pub fn not_found(self) -> String {
        self.say("notFound", &[], None)
    }
    pub fn original_location(self, path: &str) -> String {
        self.say("originalLocation", &[("path", &path)], None)
    }
    pub fn relocate(self) -> String {
        self.say("relocate", &[], None)
    }
    pub fn relocate_item(self, app: &str) -> String {
        self.say("relocateItem", &[("app", &app)], None)
    }
    pub fn has_missing_items(self) -> String {
        self.say("hasMissingItems", &[], None)
    }

    // 群組的快捷鍵：群組頁的小按鈕與彈窗
    pub fn hotkey(self) -> String {
        self.say("hotkey", &[], None)
    }
    pub fn hotkey_click_to_set(self) -> String {
        self.say("hotkeyClickToSet", &[], None)
    }
    pub fn hotkey_press_keys(self) -> String {
        self.say("hotkeyPressKeys", &[], None)
    }
    pub fn hotkey_esc_cancels(self) -> String {
        self.say("hotkeyEscCancels", &[], None)
    }
    pub fn clear_hotkey(self) -> String {
        self.say("clearHotkey", &[], None)
    }
    pub fn hotkey_unavailable(self) -> String {
        self.say("hotkeyUnavailable", &[], None)
    }
    pub fn hotkey_not_sent(self) -> String {
        self.say("hotkeyNotSent", &[], None)
    }
    pub fn hotkey_needs_auto_start(self) -> String {
        self.say("hotkeyNeedsAutoStart", &[], None)
    }
    pub fn hotkey_open_general(self) -> String {
        self.say("hotkeyOpenGeneral", &[], None)
    }
    pub fn hotkey_needs_two_modifiers(self) -> String {
        self.say("hotkeyNeedsTwoModifiers", &[], None)
    }
    pub fn hotkey_alt_f4(self) -> String {
        self.say("hotkeyAltF4", &[], None)
    }
    pub fn hotkey_needs_ctrl_or_alt(self) -> String {
        self.say("hotkeyNeedsCtrlOrAlt", &[], None)
    }
    pub fn hotkey_used_by(self, group: &str) -> String {
        self.say("hotkeyUsedBy", &[("group", &group)], None)
    }
    pub fn hotkey_no_win(self) -> String {
        self.say("hotkeyNoWin", &[], None)
    }
    pub fn hotkey_only_these_keys(self) -> String {
        self.say("hotkeyOnlyTheseKeys", &[], None)
    }
    pub fn hotkey_cannot_record(self) -> String {
        self.say("hotkeyCannotRecord", &[], None)
    }
    pub fn hotkey_enable(self) -> String {
        self.say("hotkeyEnable", &[], None)
    }
    pub fn hotkey_turned_off(self, hotkey: &str) -> String {
        self.say("hotkeyTurnedOff", &[("hotkey", &hotkey)], None)
    }
    pub fn hotkey_for(self, group: &str) -> String {
        self.say("hotkeyFor", &[("group", &group)], None)
    }

    // 加入 App 的面板
    pub fn add_apps_to(self, group: &str) -> String {
        self.say("addAppsTo", &[("group", &group)], None)
    }
    pub fn search_apps(self) -> String {
        self.say("searchApps", &[], None)
    }
    pub fn app_not_found(self) -> String {
        self.say("appNotFound", &[], None)
    }
    pub fn cancel(self) -> String {
        self.say("cancel", &[], None)
    }
    pub fn added(self) -> String {
        self.say("added", &[], None)
    }
    pub fn add(self) -> String {
        self.say("add", &[], None)
    }
    pub fn room_for_more(self, count: i32) -> String {
        self.say("roomForMore", &[("count", &count)], Some(count))
    }
    pub fn limit_reached(self, max: i32) -> String {
        self.say("limitReached", &[("max", &max)], None)
    }
    pub fn add_count(self, count: i32) -> String {
        self.say("addCount", &[("count", &count)], Some(count))
    }

    // 加入網站的面板
    pub fn add_site_to(self, group: &str) -> String {
        self.say("addSiteTo", &[("group", &group)], None)
    }
    pub fn site_address(self) -> String {
        self.say("siteAddress", &[], None)
    }
    pub fn site_name(self) -> String {
        self.say("siteName", &[], None)
    }
    pub fn site_name_hint(self) -> String {
        self.say("siteNameHint", &[], None)
    }
    pub fn site_icon(self) -> String {
        self.say("siteIcon", &[], None)
    }
    pub fn site_icon_hint(self) -> String {
        self.say("siteIconHint", &[], None)
    }
    pub fn remove_image(self) -> String {
        self.say("removeImage", &[], None)
    }
    pub fn site_not_web(self) -> String {
        self.say("siteNotWeb", &[], None)
    }
    pub fn site_address_invalid(self) -> String {
        self.say("siteAddressInvalid", &[], None)
    }
    pub fn site_address_too_long(self, max: i32) -> String {
        self.say("siteAddressTooLong", &[("max", &max)], None)
    }

    // 外觀頁；風格的名稱也用在展開後的右鍵選單
    pub fn layout(self) -> String {
        self.say("layout", &[], None)
    }
    pub fn layout_arc(self) -> String {
        self.say("layoutArc", &[], None)
    }
    pub fn layout_arc_hint(self) -> String {
        self.say("layoutArcHint", &[], None)
    }
    pub fn layout_grid(self) -> String {
        self.say("layoutGrid", &[], None)
    }
    pub fn layout_grid_hint(self) -> String {
        self.say("layoutGridHint", &[], None)
    }
    pub fn style(self) -> String {
        self.say("style", &[], None)
    }
    pub fn style_circle(self) -> String {
        self.say("styleCircle", &[], None)
    }
    pub fn style_circle_hint(self) -> String {
        self.say("styleCircleHint", &[], None)
    }
    pub fn style_fan(self) -> String {
        self.say("styleFan", &[], None)
    }
    pub fn style_fan_hint(self) -> String {
        self.say("styleFanHint", &[], None)
    }
    pub fn style_bare(self) -> String {
        self.say("styleBare", &[], None)
    }
    pub fn style_bare_hint(self) -> String {
        self.say("styleBareHint", &[], None)
    }
    pub fn feel(self) -> String {
        self.say("feel", &[], None)
    }
    pub fn feel_smooth(self) -> String {
        self.say("feelSmooth", &[], None)
    }
    pub fn feel_smooth_hint(self) -> String {
        self.say("feelSmoothHint", &[], None)
    }
    pub fn feel_soft(self) -> String {
        self.say("feelSoft", &[], None)
    }
    pub fn feel_soft_hint(self) -> String {
        self.say("feelSoftHint", &[], None)
    }
    pub fn feel_bouncy(self) -> String {
        self.say("feelBouncy", &[], None)
    }
    pub fn feel_bouncy_hint(self) -> String {
        self.say("feelBouncyHint", &[], None)
    }
    pub fn theme(self) -> String {
        self.say("theme", &[], None)
    }
    pub fn theme_system_hint(self) -> String {
        self.say("themeSystemHint", &[], None)
    }
    pub fn theme_light(self) -> String {
        self.say("themeLight", &[], None)
    }
    pub fn theme_light_hint(self) -> String {
        self.say("themeLightHint", &[], None)
    }
    pub fn theme_dark(self) -> String {
        self.say("themeDark", &[], None)
    }
    pub fn theme_dark_hint(self) -> String {
        self.say("themeDarkHint", &[], None)
    }
    pub fn preview(self) -> String {
        self.say("preview", &[], None)
    }
    pub fn play_again(self) -> String {
        self.say("playAgain", &[], None)
    }

    // 一般頁與關於頁
    pub fn startup_section(self) -> String {
        self.say("startupSection", &[], None)
    }
    pub fn open_group_section(self) -> String {
        self.say("openGroupSection", &[], None)
    }
    pub fn files_section(self) -> String {
        self.say("filesSection", &[], None)
    }
    pub fn auto_start(self) -> String {
        self.say("autoStart", &[], None)
    }
    pub fn auto_start_hint(self) -> String {
        self.say("autoStartHint", &[], None)
    }
    pub fn switch_to_open_windows(self) -> String {
        self.say("switchToOpenWindows", &[], None)
    }
    pub fn switch_to_open_windows_hint(self) -> String {
        self.say("switchToOpenWindowsHint", &[], None)
    }
    pub fn collapse_on_leave(self) -> String {
        self.say("collapseOnLeave", &[], None)
    }
    pub fn collapse_on_leave_hint(self) -> String {
        self.say("collapseOnLeaveHint", &[], None)
    }
    pub fn show_names(self) -> String {
        self.say("showNames", &[], None)
    }
    pub fn show_names_hint(self) -> String {
        self.say("showNamesHint", &[], None)
    }
    pub fn show_dots(self) -> String {
        self.say("showDots", &[], None)
    }
    pub fn show_dots_hint(self) -> String {
        self.say("showDotsHint", &[], None)
    }
    pub fn show_hint(self) -> String {
        self.say("showHint", &[], None)
    }
    pub fn show_hint_hint(self) -> String {
        self.say("showHintHint", &[], None)
    }
    pub fn on(self) -> String {
        self.say("on", &[], None)
    }
    pub fn off(self) -> String {
        self.say("off", &[], None)
    }
    pub fn auto_update(self) -> String {
        self.say("autoUpdate", &[], None)
    }
    pub fn auto_update_hint(self) -> String {
        self.say("autoUpdateHint", &[], None)
    }
    pub fn version_label(self, version: &str) -> String {
        self.say("versionLabel", &[("version", &version)], None)
    }
    pub fn never_checked(self) -> String {
        self.say("neverChecked", &[], None)
    }
    pub fn up_to_date(self, time: &str) -> String {
        self.say("upToDate", &[("time", &time)], None)
    }
    pub fn checking_for_updates(self) -> String {
        self.say("checkingForUpdates", &[], None)
    }
    pub fn update_available(self, version: &str) -> String {
        self.say("updateAvailable", &[("version", &version)], None)
    }
    pub fn downloading_update(self, version: &str, percent: i32) -> String {
        self.say("downloadingUpdate", &[("version", &version), ("percent", &percent)], None)
    }
    pub fn update_ready(self, version: &str) -> String {
        self.say("updateReady", &[("version", &version)], None)
    }
    pub fn installing_update(self, version: &str) -> String {
        self.say("installingUpdate", &[("version", &version)], None)
    }
    pub fn update_check_failed(self) -> String {
        self.say("updateCheckFailed", &[], None)
    }
    pub fn update_download_failed(self) -> String {
        self.say("updateDownloadFailed", &[], None)
    }
    pub fn update_install_failed(self, version: &str) -> String {
        self.say("updateInstallFailed", &[("version", &version)], None)
    }
    pub fn check_for_updates(self) -> String {
        self.say("checkForUpdates", &[], None)
    }
    pub fn update_now(self) -> String {
        self.say("updateNow", &[], None)
    }
    pub fn try_again(self) -> String {
        self.say("tryAgain", &[], None)
    }
    pub fn whats_new(self) -> String {
        self.say("whatsNew", &[], None)
    }
    pub fn download_manually(self) -> String {
        self.say("downloadManually", &[], None)
    }
    pub fn group_shortcuts(self) -> String {
        self.say("groupShortcuts", &[], None)
    }
    pub fn group_shortcuts_hint(self) -> String {
        self.say("groupShortcutsHint", &[], None)
    }
    pub fn open_folder(self) -> String {
        self.say("openFolder", &[], None)
    }
    pub fn settings_file(self) -> String {
        self.say("settingsFile", &[], None)
    }
    pub fn settings_file_hint(self) -> String {
        self.say("settingsFileHint", &[], None)
    }
    pub fn problem_reports(self) -> String {
        self.say("problemReports", &[], None)
    }
    pub fn problem_reports_hint(self) -> String {
        self.say("problemReportsHint", &[], None)
    }
    pub fn open_log_file(self) -> String {
        self.say("openLogFile", &[], None)
    }
    pub fn copy_diagnostics(self) -> String {
        self.say("copyDiagnostics", &[], None)
    }
    pub fn diagnostics_copied(self) -> String {
        self.say("diagnosticsCopied", &[], None)
    }
    pub fn report_problem(self) -> String {
        self.say("reportProblem", &[], None)
    }
    pub fn project_and_license(self) -> String {
        self.say("projectAndLicense", &[], None)
    }
    pub fn project_page(self) -> String {
        self.say("projectPage", &[], None)
    }
    pub fn license(self) -> String {
        self.say("license", &[], None)
    }

    // 備份與搬移：匯出、匯入與復原匯入
    pub fn backup(self) -> String {
        self.say("backup", &[], None)
    }
    pub fn backup_hint(self) -> String {
        self.say("backupHint", &[], None)
    }
    pub fn export_backup(self) -> String {
        self.say("exportBackup", &[], None)
    }
    pub fn import_backup(self) -> String {
        self.say("importBackup", &[], None)
    }
    pub fn exported(self, file: &str) -> String {
        self.say("exported", &[("file", &file)], None)
    }
    pub fn not_exported(self, reason: &str) -> String {
        self.say("notExported", &[("reason", &reason)], None)
    }
    pub fn not_imported(self, reason: &str) -> String {
        self.say("notImported", &[("reason", &reason)], None)
    }
    pub fn backup_too_large(self, max: i32) -> String {
        self.say("backupTooLarge", &[("max", &max)], None)
    }
    pub fn not_a_backup(self) -> String {
        self.say("notABackup", &[], None)
    }
    pub fn newer_backup(self) -> String {
        self.say("newerBackup", &[], None)
    }
    pub fn backup_groups_wrong(self, reason: &str) -> String {
        self.say("backupGroupsWrong", &[("reason", &reason)], None)
    }
    pub fn import_title(self, file: &str) -> String {
        self.say("importTitle", &[("file", &file)], None)
    }
    pub fn import_replaces(self, count: i32) -> String {
        self.say("importReplaces", &[("count", &count)], Some(count))
    }
    pub fn import_contains(self, count: i32) -> String {
        self.say("importContains", &[("count", &count)], Some(count))
    }
    pub fn import_pin_note(self) -> String {
        self.say("importPinNote", &[], None)
    }
    pub fn import_keep_admin(self, count: i32) -> String {
        self.say("importKeepAdmin", &[("count", &count)], Some(count))
    }
    pub fn import_now(self) -> String {
        self.say("importNow", &[], None)
    }
    pub fn imported(self) -> String {
        self.say("imported", &[], None)
    }
    pub fn imported_groups_only(self, reason: &str) -> String {
        self.say("importedGroupsOnly", &[("reason", &reason)], None)
    }
    pub fn import_not_undone(self, reason: &str) -> String {
        self.say("importNotUndone", &[("reason", &reason)], None)
    }
    pub fn only_groups_undone(self, reason: &str) -> String {
        self.say("onlyGroupsUndone", &[("reason", &reason)], None)
    }

    // 歡迎畫面
    pub fn step_of(self, step: i32, total: i32) -> String {
        self.say("stepOf", &[("step", &step), ("total", &total)], None)
    }
    pub fn choose_apps_title(self) -> String {
        self.say("chooseAppsTitle", &[], None)
    }
    pub fn choose_apps_hint(self) -> String {
        self.say("chooseAppsHint", &[], None)
    }
    pub fn looking_for_apps(self) -> String {
        self.say("lookingForApps", &[], None)
    }
    pub fn nothing_to_suggest(self) -> String {
        self.say("nothingToSuggest", &[], None)
    }
    pub fn next(self) -> String {
        self.say("next", &[], None)
    }
    pub fn make_own_groups(self) -> String {
        self.say("makeOwnGroups", &[], None)
    }
    pub fn put_on_taskbar_title(self) -> String {
        self.say("putOnTaskbarTitle", &[], None)
    }
    pub fn put_on_taskbar_hint(self) -> String {
        self.say("putOnTaskbarHint", &[], None)
    }
    pub fn put_on_taskbar_directly_hint(self) -> String {
        self.say("putOnTaskbarDirectlyHint", &[], None)
    }
    pub fn pin_from_folder_hint(self) -> String {
        self.say("pinFromFolderHint", &[], None)
    }
    pub fn put_on_taskbar(self) -> String {
        self.say("putOnTaskbar", &[], None)
    }
    pub fn checking_taskbar(self) -> String {
        self.say("checkingTaskbar", &[], None)
    }
    pub fn on_taskbar(self) -> String {
        self.say("onTaskbar", &[], None)
    }
    pub fn not_answered_yet(self) -> String {
        self.say("notAnsweredYet", &[], None)
    }
    pub fn finish(self) -> String {
        self.say("finish", &[], None)
    }

    // 提示
    pub fn changed_elsewhere(self) -> String {
        self.say("changedElsewhere", &[], None)
    }
    pub fn pin_again_to_rename(self) -> String {
        self.say("pinAgainToRename", &[], None)
    }
    pub fn cannot_unpin(self) -> String {
        self.say("cannotUnpin", &[], None)
    }
    pub fn not_unpinned(self) -> String {
        self.say("notUnpinned", &[], None)
    }
    pub fn no_answer_from_windows(self) -> String {
        self.say("noAnswerFromWindows", &[], None)
    }
    pub fn file_in_use(self) -> String {
        self.say("fileInUse", &[], None)
    }
    pub fn disk_full(self) -> String {
        self.say("diskFull", &[], None)
    }
    pub fn group_deleted(self, group: &str) -> String {
        self.say("groupDeleted", &[("group", &group)], None)
    }
    pub fn pinned_group_deleted(self, group: &str) -> String {
        self.say("pinnedGroupDeleted", &[("group", &group)], None)
    }
    pub fn files_not_added(self, group: &str) -> String {
        self.say("filesNotAdded", &[("group", &group)], None)
    }
    pub fn app_removed(self, app: &str) -> String {
        self.say("appRemoved", &[("app", &app)], None)
    }
    pub fn not_saved(self, reason: &str) -> String {
        self.say("notSaved", &[("reason", &reason)], None)
    }
    pub fn style_not_saved(self, reason: &str) -> String {
        self.say("styleNotSaved", &[("reason", &reason)], None)
    }
    pub fn not_pinned(self, group: &str) -> String {
        self.say("notPinned", &[("group", &group)], None)
    }
    pub fn not_pinned_open_folder(self, group: &str) -> String {
        self.say("notPinnedOpenFolder", &[("group", &group)], None)
    }
    pub fn shortcuts_not_updated(self, reason: &str) -> String {
        self.say("shortcutsNotUpdated", &[("reason", &reason)], None)
    }
    pub fn cannot_open(self, name: &str, reason: &str) -> String {
        self.say("cannotOpen", &[("name", &name), ("reason", &reason)], None)
    }
    pub fn cannot_open_shortcuts_folder(self, reason: &str) -> String {
        self.say("cannotOpenShortcutsFolder", &[("reason", &reason)], None)
    }
    pub fn shortcut_name_taken(self, path: &str) -> String {
        self.say("shortcutNameTaken", &[("path", &path)], None)
    }
    pub fn backup_failed(self, reason: &str) -> String {
        self.say("backupFailed", &[("reason", &reason)], None)
    }

    // 展開後的 App，給輔助工具讀
    pub fn running(self) -> String {
        self.say("running", &[], None)
    }
    /// 兩個以上的視窗才用這一句。
    pub fn running_windows(self, count: i32) -> String {
        self.say("runningWindows", &[("count", &count)], Some(count))
    }

    // 再開一個開著的 App
    pub fn open_new_window(self) -> String {
        self.say("openNewWindow", &[], None)
    }
    pub fn open_new_window_keys(self) -> String {
        self.say("openNewWindowKeys", &[], None)
    }
    pub fn open_new_window_hint(self) -> String {
        self.say("openNewWindowHint", &[], None)
    }
    /// 啟動群組裡還沒開著的 App；count 是有幾個。
    pub fn open_all(self, count: i32) -> String {
        self.say("openAll", &[("count", &count)], None)
    }

    // 拖曳時游標旁的說明；放滿與已經在群組裡用群組頁的那兩句
    pub fn drop_into_group(self, group: &str) -> String {
        self.say("dropIntoGroup", &[("group", &group)], None)
    }
    pub fn only_files(self) -> String {
        self.say("onlyFiles", &[], None)
    }
    pub fn open_with(self, app: &str) -> String {
        self.say("openWith", &[("app", &app)], None)
    }
    /// 打不開的原因：命令列放不下這麼多檔案。
    pub fn too_many_files(self) -> String {
        self.say("tooManyFiles", &[], None)
    }
    /// 拖圖示排順序：放開就移到現在的位置。
    pub fn move_here(self) -> String {
        self.say("moveHere", &[], None)
    }
    /// 拖圖示排順序：放開就回到原位，什麼都不改。
    pub fn put_back(self) -> String {
        self.say("putBack", &[], None)
    }
    /// 拖圖示到另一個群組的按鈕上：放開就搬過去。
    pub fn move_to_group(self, group: &str) -> String {
        self.say("moveToGroup", &[("group", &group)], None)
    }
    /// 拖圖示到另一個群組的按鈕上，但是那一組已經有同一個。
    pub fn already_in_that_group(self, group: &str) -> String {
        self.say("alreadyInThatGroup", &[("group", &group)], None)
    }

    // 系統管理員身分；第二句也用在設定視窗
    pub fn run_as_admin(self) -> String {
        self.say("runAsAdmin", &[], None)
    }
    pub fn always_run_as_admin(self) -> String {
        self.say("alwaysRunAsAdmin", &[], None)
    }

    // 選單與訊息視窗
    pub fn settings_command(self) -> String {
        self.say("settingsCommand", &[], None)
    }
    pub fn exit_command(self) -> String {
        self.say("exitCommand", &[], None)
    }
    pub fn no_groups_installed(self) -> String {
        self.say("noGroupsInstalled", &[], None)
    }
    pub fn background_not_responding(self) -> String {
        self.say("backgroundNotResponding", &[], None)
    }
    pub fn settings_not_responding(self) -> String {
        self.say("settingsNotResponding", &[], None)
    }
    pub fn running_as_administrator(self) -> String {
        self.say("runningAsAdministrator", &[], None)
    }
    pub fn unknown_command(self) -> String {
        self.say("unknownCommand", &[], None)
    }
    pub fn group_id_placeholder(self) -> String {
        self.say("groupIdPlaceholder", &[], None)
    }
    pub fn group_not_found(self, group: &str) -> String {
        self.say("groupNotFound", &[("group", &group)], None)
    }
    pub fn cannot_open_settings(self, reason: &str) -> String {
        self.say("cannotOpenSettings", &[("reason", &reason)], None)
    }
    pub fn problem(self, reason: &str, log_file: &str) -> String {
        self.say("problem", &[("reason", &reason), ("logFile", &log_file)], None)
    }

    // groups.json 的錯誤
    pub fn no_groups_list(self) -> String {
        self.say("noGroupsList", &[], None)
    }
    pub fn not_utf8(self) -> String {
        self.say("notUtf8", &[], None)
    }
    pub fn incomplete_escape(self) -> String {
        self.say("incompleteEscape", &[], None)
    }
    pub fn cannot_read_groups(self, reason: &str) -> String {
        self.say("cannotReadGroups", &[("reason", &reason)], None)
    }
    pub fn format_error(self, line: i32, column: i32) -> String {
        self.say("formatError", &[("line", &line), ("column", &column)], None)
    }
    pub fn invalid_group_id(self, number: i32, id: &str) -> String {
        self.say("invalidGroupId", &[("number", &number), ("id", &id)], None)
    }
    pub fn duplicate_group_id(self, id: &str) -> String {
        self.say("duplicateGroupId", &[("id", &id)], None)
    }
    pub fn group_has_no_apps(self, group: &str) -> String {
        self.say("groupHasNoApps", &[("group", &group)], None)
    }
    pub fn group_has_too_many_apps(self, group: &str, max: i32) -> String {
        self.say("groupHasTooManyApps", &[("group", &group), ("max", &max)], None)
    }
    pub fn app_has_no_target(self, group: &str, app: &str) -> String {
        self.say("appHasNoTarget", &[("group", &group), ("app", &app)], None)
    }
    pub fn unnamed_app(self, number: i32) -> String {
        self.say("unnamedApp", &[("number", &number)], None)
    }
    pub fn duplicate_property(self, name: &str) -> String {
        self.say("duplicateProperty", &[("name", &name)], None)
    }

    // 建議的群組
    pub fn browser_group(self) -> String {
        self.say("browserGroup", &[], None)
    }
    pub fn chat_group(self) -> String {
        self.say("chatGroup", &[], None)
    }
    pub fn work_group(self) -> String {
        self.say("workGroup", &[], None)
    }
    pub fn media_group(self) -> String {
        self.say("mediaGroup", &[], None)
    }
    pub fn games_group(self) -> String {
        self.say("gamesGroup", &[], None)
    }
    pub fn development_group(self) -> String {
        self.say("developmentGroup", &[], None)
    }
    pub fn ai_design_group(self) -> String {
        self.say("aiDesignGroup", &[], None)
    }
}

/// 測試固定用繁體中文，才不會讀到使用者真的設定。
fn read_choice() -> Option<LanguageChoice> {
    if cfg!(test) {
        return Some(LanguageChoice::Set(Language::ZhHant));
    }
    settings::try_load(&paths::settings_file()).map(|settings| settings.language)
}
