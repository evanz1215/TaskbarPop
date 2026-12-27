using Microsoft.Win32;
using TaskbarPop.Core;

namespace TaskbarPop.Host;

/// <summary>
/// 開機時自動啟動。機碼都在 HKEY_CURRENT_USER 底下，位置由參數傳入，測試才不會動到真的啟動項目。
/// 讀寫失敗時丟 IOException、UnauthorizedAccessException 或 SecurityException。
/// </summary>
internal sealed class AutoStart(string runKey, string approvedKey, string exePath)
{
    public const string ValueName = "TaskbarPop";

    public static AutoStart ForCurrentUser() => new(
        @"Software\Microsoft\Windows\CurrentVersion\Run",
        @"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
        Environment.ProcessPath!);

    /// <summary>決定狀態的兩個機碼，任何一個變動都要重讀 IsOn。</summary>
    public IReadOnlyList<string> Keys => [runKey, approvedKey];

    /// <summary>用別的資料夾執行時不能改，否則會蓋掉正式那一份的設定。</summary>
    public static bool CanChange => string.IsNullOrWhiteSpace(Environment.GetEnvironmentVariable(AppPaths.HomeVariable));

    public bool IsOn
    {
        get
        {
            using var run = Registry.CurrentUser.OpenSubKey(runKey);
            if (run?.GetValue(ValueName) is null)
                return false;
            // 在 Windows 設定或工作管理員停用時，啟動項目還在，另外記一筆：第一個位元組是奇數代表停用。
            using var approved = Registry.CurrentUser.OpenSubKey(approvedKey);
            return approved?.GetValue(ValueName) is not byte[] { Length: > 0 } mark || mark[0] % 2 == 0;
        }
    }

    public void TurnOn()
    {
        EnsureCanChange();
        using var run = Registry.CurrentUser.CreateSubKey(runKey);
        run.SetValue(ValueName, $"\"{exePath}\" --background");
        Delete(approvedKey);
    }

    public void TurnOff()
    {
        EnsureCanChange();
        Delete(runKey);
        Delete(approvedKey);
    }

    /// <summary>解除安裝時用：啟動項目指向這個執行檔時才移除，別的位置的那一份不動。</summary>
    public void RemoveOwn()
    {
        EnsureCanChange();
        string? command;
        using (var run = Registry.CurrentUser.OpenSubKey(runKey))
            command = run?.GetValue(ValueName) as string;
        if (command?.StartsWith($"\"{exePath}\"", StringComparison.OrdinalIgnoreCase) == true)
            TurnOff();
    }

    private static void EnsureCanChange()
    {
        if (!CanChange)
            throw new InvalidOperationException($"設定了 {AppPaths.HomeVariable} 時不能改開機自動啟動。");
    }

    private static void Delete(string keyPath)
    {
        using var key = Registry.CurrentUser.OpenSubKey(keyPath, writable: true);
        key?.DeleteValue(ValueName, throwOnMissingValue: false);
    }
}
