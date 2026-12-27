using System.Diagnostics;
using System.Runtime.InteropServices;
using TaskbarPop.Core;
using TaskbarPop.Shell;

namespace TaskbarPop.Host;

internal static class Installer
{
    /// <summary>準備 groups.json、圖示與捷徑。要在 STA 執行緒呼叫，回傳程式的結束碼。</summary>
    public static int Run(bool openFolder) => Run(openFolder, Environment.ProcessPath!, MessageDialog.Show);

    /// <param name="exePath">捷徑要指向的執行檔。</param>
    internal static int Run(bool openFolder, string exePath, Action<string> show)
    {
        DefaultGroups.WriteIfMissing(AppPaths.GroupsFile, AppCatalog.List);
        var config = GroupConfigLoader.Load(AppPaths.GroupsFile);
        List<string> messages = [.. config.Errors];
        var written = UpdateShortcuts(config, exePath, messages);

        if (openFolder)
        {
            using var explorer = Process.Start(new ProcessStartInfo(AppPaths.ShortcutsFolder) { UseShellExecute = true });
        }
        if (config.Errors.Count == 0 && written.Count == 0 && config.EmptyGroups.Count == 0)
            messages.Add(Texts.Current.NoGroupsInstalled);
        if (messages.Count > 0)
            show(string.Join("\n", messages));
        return config.Errors.Count > 0 ? 1 : 0;
    }

    /// <summary>
    /// 安裝檔複製完檔案後呼叫：更新已經有的群組的捷徑與圖示。還沒有 groups.json 時不產生任何檔案。
    /// 安裝可能是安靜模式，所以不顯示訊息：失敗與 groups.json 寫錯的地方都寫進 error.log，結束碼一律是 0。
    /// </summary>
    public static int AfterInstall() => AfterInstall(Environment.ProcessPath!);

    internal static int AfterInstall(string exePath)
    {
        if (!File.Exists(AppPaths.GroupsFile))
            return 0;
        try
        {
            var config = GroupConfigLoader.Load(AppPaths.GroupsFile);
            if (config.Errors.Count > 0)
                ErrorLog.Write(new InvalidDataException(string.Join("\n", config.Errors)));
            // 設定捷徑沒有更新時，UpdateShortcuts 已經寫進 error.log 了。
            UpdateShortcuts(config, exePath, []);
        }
        catch (Exception ex)
        {
            ErrorLog.Write(ex);
        }
        return 0;
    }

    /// <summary>安裝最後一頁勾選桌面捷徑時由安裝檔呼叫。不顯示訊息：失敗寫進 error.log，結束碼是 1。</summary>
    public static int AddToDesktop() => AddToDesktop(Environment.ProcessPath!);

    internal static int AddToDesktop(string exePath)
    {
        try
        {
            ShortcutWriter.WriteDesktop(AppPaths.DesktopFolder, exePath);
            return 0;
        }
        catch (Exception ex)
        {
            ErrorLog.Write(ex);
            return 1;
        }
    }

    /// <summary>重建所有群組與設定視窗的捷徑，回傳群組 id 對應的捷徑路徑。</summary>
    /// <param name="messages">設定捷徑沒有更新時，加上要告訴使用者的話。</param>
    private static IReadOnlyDictionary<string, string> UpdateShortcuts(GroupConfig config, string exePath, List<string> messages)
    {
        // 設定有錯時，少掉的群組可能只是打錯字，舊捷徑先留著。
        var removeOld = config.Errors.Count == 0;
        var written = ShortcutWriter.Rebuild(config.Groups, config.EmptyGroups, exePath,
            AppPaths.ShortcutsFolder, AppPaths.IconsFolder, removeOld);
        if (AppPaths.StartMenuFolder is { } startMenu)
            ShortcutWriter.UpdateStartMenu(startMenu, written, config.EmptyGroups, exePath, AppPaths.IconsFolder, [], removeOld);
        try
        {
            ShortcutWriter.WriteSettings(AppPaths.ShortcutsFolder, exePath);
        }
        // 不能算失敗：群組都做好了。
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or COMException)
        {
            ErrorLog.Write(ex);
            messages.Add(Texts.Current.ShortcutsNotUpdated(SafeFile.Reason(ex)));
        }
        AppCatalog.RefreshIcons();
        return written;
    }
}
