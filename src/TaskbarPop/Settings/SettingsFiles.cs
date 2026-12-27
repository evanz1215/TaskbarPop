using TaskbarPop.Core;
using TaskbarPop.Update;

namespace TaskbarPop.Settings;

/// <summary>設定視窗會讀寫的位置；測試時換成暫存資料夾。</summary>
/// <param name="Exe">捷徑要指向的執行檔。</param>
/// <param name="StartMenu">開始功能表裡放群組捷徑的資料夾；null 時完全不碰開始功能表，也不能釘選。</param>
/// <param name="UpdateState">背景程式寫的更新狀態；null 時沒有更新功能，一般頁不顯示自動更新與版本。</param>
internal sealed record SettingsFiles(
    string Groups, string Settings, string Shortcuts, string Icons, string Exe, string? StartMenu = null, string? UpdateState = null)
{
    public static SettingsFiles ForCurrentUser() =>
        new(AppPaths.GroupsFile, AppPaths.SettingsFile, AppPaths.ShortcutsFolder, AppPaths.IconsFolder, Environment.ProcessPath!, AppPaths.StartMenuFolder,
            AppPaths.CanUpdate ? UpdateFiles.ForCurrentUser().State : null);
}
