using System.ComponentModel;
using System.Diagnostics;
using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.Shell;

namespace TaskbarPop.Settings;

/// <summary>打開設定檔與捷徑資料夾。成功時回 null，否則回要告訴使用者的話。</summary>
internal static class OpenTarget
{
    /// <summary>用系統預設的程式；沒有指定時用記事本。</summary>
    public static string? GroupsFile(SettingsFiles files)
    {
        var name = Path.GetFileName(files.Groups);
        if (FileAssociation.Exists(Path.GetExtension(name)))
            return AppLauncher.Launch(new PopItem(name, null, files.Groups)).Message;
        try
        {
            using var notepad = Process.Start(new ProcessStartInfo("notepad.exe") { ArgumentList = { files.Groups } });
            return null;
        }
        catch (Win32Exception ex)
        {
            ErrorLog.Write(ex);
            return Texts.Current.CannotOpen(name, SafeFile.Reason(ex));
        }
    }

    public static string? ShortcutsFolder(SettingsFiles files) =>
        AppLauncher.Launch(new PopItem("", null, files.Shortcuts), (texts, reason) => texts.CannotOpenShortcutsFolder(reason)).Message;
}
