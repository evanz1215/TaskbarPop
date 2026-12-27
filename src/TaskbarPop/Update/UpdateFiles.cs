using TaskbarPop.Core;

namespace TaskbarPop.Update;

/// <summary>updates 資料夾裡的檔案，以及安裝檔留下的舊程式。</summary>
internal sealed class UpdateFiles(string folder, string oldApp)
{
    public const string PartExtension = ".part";

    private const string InstallerPrefix = "TaskbarPop-Setup-";
    private const string InstallerExtension = ".exe";

    public static UpdateFiles ForCurrentUser() => new(AppPaths.UpdatesFolder, AppPaths.OldAppFolder);

    public string Folder => folder;
    public string State => Path.Combine(folder, "state.json");
    public string InstallLog => Path.Combine(folder, "install.log");

    /// <summary>上一次安裝沒有完成，app 裡可能新舊混在一起。</summary>
    public bool IsInstallIncomplete => Directory.Exists(oldApp);

    public static string InstallerName(string version) => $"{InstallerPrefix}{version}{InstallerExtension}";

    public string Installer(string version) => Path.Combine(folder, InstallerName(version));

    /// <summary>
    /// 刪掉用不到的安裝檔、下載到一半的檔案與安裝記錄。正在下載或安裝時不能呼叫。
    /// 剛裝好時安裝檔還開著它們，刪不掉的留到下一次，不算錯誤。
    /// </summary>
    public void Tidy(UpdateState state)
    {
        var keep = state.Status is UpdateStatus.Ready or UpdateStatus.Installing or UpdateStatus.InstallFailed
            ? InstallerName(state.Version!) : null;
        try
        {
            if (!Directory.Exists(folder))
                return;
            foreach (var path in Directory.GetFiles(folder, InstallerPrefix + "*"))
            {
                var name = Path.GetFileName(path);
                if (IsOwn(name) && name != keep)
                    TryDelete(path);
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return;
        }
        // 沒有裝好時留著，才查得出原因。
        if (state.Status is not (UpdateStatus.Installing or UpdateStatus.InstallFailed))
            TryDelete(InstallLog);
    }

    public static void TryDelete(string path)
    {
        try { File.Delete(path); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
    }

    private static bool IsOwn(string name)
    {
        if (name.EndsWith(PartExtension, StringComparison.Ordinal))
            name = name[..^PartExtension.Length];
        return name.StartsWith(InstallerPrefix, StringComparison.Ordinal) && name.EndsWith(InstallerExtension, StringComparison.Ordinal)
            && UpdateVersion.IsValid(name[InstallerPrefix.Length..^InstallerExtension.Length]);
    }
}
