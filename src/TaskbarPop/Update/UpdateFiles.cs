using TaskbarPop.Core;

namespace TaskbarPop.Update;

/// <summary>updates 資料夾裡的檔案，以及安裝檔留下的舊程式。</summary>
internal sealed class UpdateFiles(string folder, string oldApp)
{
    public const string PartExtension = ".part";

    private const string InstallerPrefix = "TaskbarPop-Setup-";
    private const string InstallerExtension = ".exe";
    private const string StateName = "state.json";
    private const string InstallLogName = "install.log";

    public static UpdateFiles ForCurrentUser() => new(AppPaths.UpdatesFolder, AppPaths.OldAppFolder);

    public string Folder => folder;
    public string State => Path.Combine(folder, StateName);
    public string InstallLog => Path.Combine(folder, InstallLogName);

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
                if (IsInstaller(name) && name != keep)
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

    /// <summary>解除安裝時要刪的：所有自己產生的檔案，不含使用者放進來的。資料夾要存在。</summary>
    public IReadOnlyList<string> Own() => [.. Directory.GetFiles(folder).Where(path => IsOwn(Path.GetFileName(path)))];

    public static void TryDelete(string path)
    {
        try { File.Delete(path); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
    }

    // 寫到一半時程式被結束，會留下 SafeFile 的暫存檔。
    private static bool IsOwn(string name) => name is StateName or InstallLogName || IsInstaller(name)
        || (name.StartsWith(StateName + ".", StringComparison.Ordinal) && name.EndsWith(".tmp", StringComparison.Ordinal));

    private static bool IsInstaller(string name)
    {
        if (name.EndsWith(PartExtension, StringComparison.Ordinal))
            name = name[..^PartExtension.Length];
        return name.StartsWith(InstallerPrefix, StringComparison.Ordinal) && name.EndsWith(InstallerExtension, StringComparison.Ordinal)
            && UpdateVersion.IsValid(name[InstallerPrefix.Length..^InstallerExtension.Length]);
    }
}
