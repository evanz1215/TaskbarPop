using System.Runtime.CompilerServices;

namespace TaskbarPop.Core;

/// <summary>
/// 所有給人看的文字，每種語言一個物件。內容在 Locales 的 JSON 檔，key 是成員名稱的第一個字母改小寫，參數名稱也要相同；
/// 少翻一句或寫錯由測試擋下。翻譯的規則在 docs/i18n-spec.md。
/// 屬性要是 public，設定視窗的畫面才能繫結。
/// </summary>
internal sealed class Texts(Messages messages)
{
    private static volatile Texts? _current;

    /// <summary>目前的語言，任何執行緒都可以用。第一次用到時才讀設定。</summary>
    public static Texts Current
    {
        get
        {
            if (_current is null)
                Interlocked.CompareExchange(ref _current, Languages.TextsFor(ReadChoice() ?? LanguageChoice.System), null);
            return _current!;
        }
    }

    /// <summary>讀使用者選的語言；暫時讀不到時回 null。測試時換掉，才不會讀到使用者真的設定。</summary>
    internal static Func<LanguageChoice?> ReadChoice { get; set; } = ReadSettings;

    public static void Use(LanguageChoice choice) => _current = Languages.TextsFor(choice);

    /// <summary>重讀設定再回傳目前的語言，背景程式要顯示文字前用。暫時讀不到時維持原本的語言。</summary>
    public static Texts Reload()
    {
        if (ReadChoice() is { } choice)
            Use(choice);
        return Current;
    }

    /// <summary>回到還沒決定語言的狀態，測試用。</summary>
    internal static void Forget() => _current = null;

    internal static LanguageChoice? ReadSettings() => PopSettings.TryLoad(AppPaths.SettingsFile)?.Language;

    /// <param name="count">決定用單數還是複數的數字；不分的句子不用給。</param>
    private string Say((string Name, object? Value)[]? arguments = null, int? count = null, [CallerMemberName] string member = "") =>
        messages.Say(char.ToLowerInvariant(member[0]) + member[1..], arguments ?? [], count);

    /* ---------- 語言 ---------- */

    public string OwnName => Say();
    public string LanguageLabel => Say();
    public string LanguageHint => Say();
    public string UseSystemSetting => Say();

    /* ---------- 設定視窗 ---------- */

    public string SettingsTitle => Say();
    public string ChangesApplyRightAway => Say();
    public string Pages => Say();
    public string GroupsPage => Say();
    public string AppearancePage => Say();
    public string GeneralPage => Say();
    public string Ok => Say();
    public string Undo => Say();

    /* ---------- 群組頁 ---------- */

    public string OpenShortcutsFolder => Say();
    public string GroupsFileHasErrors => Say();
    public string OpenGroupsFile => Say();
    public string NewGroup => Say();
    public string NewGroupName => Say();
    public string NoGroups => Say();
    public string GroupName => Say();
    public string DeleteGroup => Say();
    public string ShowOnTaskbar => Say();
    public string WaitingForWindows => Say();
    public string AddAnAppFirst => Say();
    public string DragToReorder => Say();
    public string DisplayName => Say();
    public string RemoveFromGroup => Say();
    public string EmptyGroupHint => Say();
    public string EmptyGroupNote => Say();
    public string AddApps => Say();
    public string BrowseFiles => Say();
    public string DropToAdd => Say();
    public string NoApps => Say();
    public string AlreadyInGroup => Say();
    public string GroupIsFull(int max) => Say([(nameof(max), max)]);
    public string CountOfMax(int count, int max) => Say([(nameof(count), count), (nameof(max), max)]);
    public string ShortcutReady(string group) => Say([(nameof(group), group)]);
    public string NameTooLong(int max) => Say([(nameof(max), max)]);
    public string AppCount(int count) => Say([(nameof(count), count)], count);
    public string Reorder(string app) => Say([(nameof(app), app)]);
    public string Remove(string app) => Say([(nameof(app), app)]);
    public string AlwaysRunAppAsAdmin(string app) => Say([(nameof(app), app)]);
    public string ChangeIcon => Say();
    public string ChangeGroupIcon => Say();
    public string ChangeIconOf(string app) => Say([(nameof(app), app)]);
    public string ChooseImage => Say();
    public string RestoreIcon => Say();
    public string ImagesAndPrograms => Say();
    public string IconNotChanged(string file) => Say([(nameof(file), file)]);
    public string NotAllAdded(int max, int left) => Say([(nameof(max), max), (nameof(left), left)], left);

    /* ---------- 加入 App 的面板 ---------- */

    public string AddAppsTo(string group) => Say([(nameof(group), group)]);
    public string SearchApps => Say();
    public string AppNotFound => Say();
    public string Cancel => Say();
    public string Added => Say();
    public string Add => Say();
    public string RoomForMore(int count) => Say([(nameof(count), count)], count);
    public string LimitReached(int max) => Say([(nameof(max), max)]);
    public string AddCount(int count) => Say([(nameof(count), count)], count);

    /* ---------- 外觀頁；風格的名稱也用在展開後的右鍵選單 ---------- */

    public string Style => Say();
    public string StyleCircle => Say();
    public string StyleCircleHint => Say();
    public string StyleFan => Say();
    public string StyleFanHint => Say();
    public string StyleBare => Say();
    public string StyleBareHint => Say();
    public string Feel => Say();
    public string FeelSmooth => Say();
    public string FeelSmoothHint => Say();
    public string FeelSoft => Say();
    public string FeelSoftHint => Say();
    public string FeelBouncy => Say();
    public string FeelBouncyHint => Say();
    public string Theme => Say();
    public string ThemeSystemHint => Say();
    public string ThemeLight => Say();
    public string ThemeLightHint => Say();
    public string ThemeDark => Say();
    public string ThemeDarkHint => Say();
    public string Preview => Say();
    public string PlayAgain => Say();

    /* ---------- 一般頁 ---------- */

    public string AutoStart => Say();
    public string AutoStartHint => Say();
    public string SwitchToOpenWindows => Say();
    public string SwitchToOpenWindowsHint => Say();
    public string On => Say();
    public string Off => Say();
    public string AutoUpdate => Say();
    public string AutoUpdateHint => Say();
    public string VersionLabel(string version) => Say([(nameof(version), version)]);
    public string NeverChecked => Say();
    public string UpToDate(string time) => Say([(nameof(time), time)]);
    public string CheckingForUpdates => Say();
    public string UpdateAvailable(string version) => Say([(nameof(version), version)]);
    public string DownloadingUpdate(string version, int percent) => Say([(nameof(version), version), (nameof(percent), percent)]);
    public string UpdateReady(string version) => Say([(nameof(version), version)]);
    public string InstallingUpdate(string version) => Say([(nameof(version), version)]);
    public string UpdateCheckFailed => Say();
    public string UpdateDownloadFailed => Say();
    public string UpdateInstallFailed(string version) => Say([(nameof(version), version)]);
    public string CheckForUpdates => Say();
    public string UpdateNow => Say();
    public string TryAgain => Say();
    public string WhatsNew => Say();
    public string DownloadManually => Say();
    public string GroupShortcuts => Say();
    public string GroupShortcutsHint => Say();
    public string OpenFolder => Say();
    public string SettingsFile => Say();
    public string SettingsFileHint => Say();

    /* ---------- 歡迎畫面 ---------- */

    public string StepOf(int step, int total) => Say([(nameof(step), step), (nameof(total), total)]);
    public string ChooseAppsTitle => Say();
    public string ChooseAppsHint => Say();
    public string LookingForApps => Say();
    public string NothingToSuggest => Say();
    public string Next => Say();
    public string MakeOwnGroups => Say();
    public string PutOnTaskbarTitle => Say();
    public string PutOnTaskbarHint => Say();
    public string PutOnTaskbarDirectlyHint => Say();
    public string PinFromFolderHint => Say();
    public string PutOnTaskbar => Say();
    public string CheckingTaskbar => Say();
    public string OnTaskbar => Say();
    public string NotAnsweredYet => Say();
    public string Finish => Say();

    /* ---------- 提示 ---------- */

    public string ChangedElsewhere => Say();
    public string PinAgainToRename => Say();
    public string CannotUnpin => Say();
    public string NotUnpinned => Say();
    public string NoAnswerFromWindows => Say();
    public string FileInUse => Say();
    public string DiskFull => Say();
    public string GroupDeleted(string group) => Say([(nameof(group), group)]);
    public string PinnedGroupDeleted(string group) => Say([(nameof(group), group)]);
    public string FilesNotAdded(string group) => Say([(nameof(group), group)]);
    public string AppRemoved(string app) => Say([(nameof(app), app)]);
    public string NotSaved(string reason) => Say([(nameof(reason), reason)]);
    public string StyleNotSaved(string reason) => Say([(nameof(reason), reason)]);
    public string NotPinned(string group) => Say([(nameof(group), group)]);
    public string NotPinnedOpenFolder(string group) => Say([(nameof(group), group)]);
    public string ShortcutsNotUpdated(string reason) => Say([(nameof(reason), reason)]);
    public string CannotOpen(string name, string reason) => Say([(nameof(name), name), (nameof(reason), reason)]);
    public string CannotOpenShortcutsFolder(string reason) => Say([(nameof(reason), reason)]);
    public string ShortcutNameTaken(string path) => Say([(nameof(path), path)]);
    public string BackupFailed(string reason) => Say([(nameof(reason), reason)]);

    /* ---------- 展開後的 App，給輔助工具讀 ---------- */

    public string Running => Say();

    /* ---------- 再開一個開著的 App ---------- */

    public string OpenNewWindow => Say();
    public string OpenNewWindowKeys => Say();
    public string OpenNewWindowHint => Say();

    /* ---------- 系統管理員身分；第二句也用在設定視窗 ---------- */

    public string RunAsAdmin => Say();
    public string AlwaysRunAsAdmin => Say();

    /* ---------- 選單與訊息視窗 ---------- */

    public string SettingsCommand => Say();
    public string ExitCommand => Say();
    public string NoGroupsInstalled => Say();
    public string BackgroundNotResponding => Say();
    public string SettingsNotResponding => Say();
    public string RunningAsAdministrator => Say();
    public string UnknownCommand => Say();
    public string GroupIdPlaceholder => Say();
    public string GroupNotFound(string group) => Say([(nameof(group), group)]);
    public string CannotOpenSettings(string reason) => Say([(nameof(reason), reason)]);
    public string Problem(string reason, string logFile) => Say([(nameof(reason), reason), (nameof(logFile), logFile)]);

    /* ---------- groups.json 的錯誤 ---------- */

    public string NoGroupsList => Say();
    public string NotUtf8 => Say();
    public string IncompleteEscape => Say();
    public string CannotReadGroups(string reason) => Say([(nameof(reason), reason)]);
    public string FormatError(int line, int column) => Say([(nameof(line), line), (nameof(column), column)]);
    public string InvalidGroupId(int number, string id) => Say([(nameof(number), number), (nameof(id), id)]);
    public string DuplicateGroupId(string id) => Say([(nameof(id), id)]);
    public string GroupHasNoApps(string group) => Say([(nameof(group), group)]);
    public string GroupHasTooManyApps(string group, int max) => Say([(nameof(group), group), (nameof(max), max)]);
    public string AppHasNoTarget(string group, string app) => Say([(nameof(group), group), (nameof(app), app)]);
    public string UnnamedApp(int number) => Say([(nameof(number), number)]);
    public string DuplicateProperty(string name) => Say([(nameof(name), name)]);

    /* ---------- 建議的群組 ---------- */

    public string BrowserGroup => Say();
    public string ChatGroup => Say();
    public string WorkGroup => Say();
    public string MediaGroup => Say();
    public string GamesGroup => Say();
    public string DevelopmentGroup => Say();
    public string AiDesignGroup => Say();
}
