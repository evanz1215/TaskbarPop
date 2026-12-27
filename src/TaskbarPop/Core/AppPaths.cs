namespace TaskbarPop.Core;

internal static class AppPaths
{
    public const string HomeVariable = "TASKBARPOP_HOME";
    public const string TrayVariable = "TASKBARPOP_TRAY";

    public static string Home
    {
        get
        {
            var custom = Environment.GetEnvironmentVariable(HomeVariable);
            return string.IsNullOrWhiteSpace(custom)
                ? DefaultHome
                : Path.GetFullPath(custom);
        }
    }

    public static string GroupsFile => Path.Combine(Home, "groups.json");
    public static string SettingsFile => Path.Combine(Home, "settings.json");
    public static string ShortcutsFolder => Path.Combine(Home, "shortcuts");
    public static string IconsFolder => Path.Combine(Home, "icons");
    public static string AppFolder => Path.Combine(Home, "app");
    public static string ErrorLogFile => Path.Combine(Home, "error.log");

    /// <summary>
    /// 開始功能表裡放群組捷徑的資料夾。Home 不是預設的位置時是 null，這時不能碰開始功能表。
    /// 用路徑判斷而不是看有沒有設定環境變數，因為它也可能指向預設的位置。
    /// </summary>
    public static string? StartMenuFolder => IsDefaultHome
        ? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), "TaskbarPop")
        : null;

    /// <summary>
    /// 放桌面捷徑的資料夾，位置向 Windows 查，因為桌面可能搬到 OneDrive。
    /// 只要設了環境變數就用 Home 裡的 desktop，就算它指向預設的位置：真的桌面一定不會被動到。
    /// </summary>
    public static string DesktopFolder => string.IsNullOrWhiteSpace(Environment.GetEnvironmentVariable(HomeVariable))
        ? Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory, Environment.SpecialFolderOption.DoNotVerify)
        : Path.Combine(Home, "desktop");

    /// <summary>
    /// 要不要在右下角放圖示。用別的資料夾執行時不放，測試才不會動到使用者的工作列；檢查腳本用環境變數要求照放。
    /// </summary>
    public static bool ShowsTrayIcon => IsDefaultHome || Environment.GetEnvironmentVariable(TrayVariable) == "1";

    private static bool IsDefaultHome =>
        string.Equals(Normalized(Home), Normalized(DefaultHome), StringComparison.OrdinalIgnoreCase);

    private static string DefaultHome => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".taskbarpop");

    private static string Normalized(string path) => Path.TrimEndingDirectorySeparator(Path.GetFullPath(path));
}
