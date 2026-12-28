using System.Diagnostics;
using TaskbarPop.Core;

namespace TaskbarPop.Update;

/// <summary>啟動安裝檔，以及看它是不是正在換檔案。</summary>
internal static class UpdateInstaller
{
    /// <summary>安裝檔執行時才有的互斥鎖，和 setup.iss 的 SetupMutex 相同。</summary>
#if UPDATE_TEST
    public const string SetupMutex = "TaskbarPop-Test-Setup";
#else
    public const string SetupMutex = "TaskbarPop-Setup";
#endif

    /// <summary>
    /// 安裝檔正在換檔案。這時要成為背景程式或設定視窗的那一份要直接結束，才不會占用正在換的檔案，也不會誤以為安裝失敗。
    /// </summary>
    public static bool IsReplacingFiles() => IsReplacingFiles(SetupMutex, AppPaths.OldAppFolder);

    // 先看資料夾：平常沒有它，不用再查互斥鎖。
    internal static bool IsReplacingFiles(string setupMutex, string oldApp) => Directory.Exists(oldApp) && IsRunning(setupMutex);

    /// <summary>安裝檔正在執行，不管它換檔案了沒有。</summary>
    public static bool IsRunning() => IsRunning(SetupMutex);

    internal static bool IsRunning(string setupMutex)
    {
        try
        {
            if (!Mutex.TryOpenExisting(setupMutex, out var mutex))
                return false;
            mutex.Dispose();
            return true;
        }
        // 有這個互斥鎖，只是安裝檔是用系統管理員身分執行的。
        catch (UnauthorizedAccessException)
        {
            return true;
        }
    }

    public static ProcessStartInfo StartInfo(string installer, UpdateFiles files) => new(installer)
    {
        ArgumentList = { "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", $"/LOG={files.InstallLog}" },
        // 沒有指定時會繼承 app，安裝檔就換不掉那個資料夾。
        WorkingDirectory = files.Folder,
    };

    /// <summary>啟動不了時立刻丟例外；回傳的工作在安裝檔結束時完成。</summary>
    public static Task Launch(ProcessStartInfo start) => WaitForExitAsync(Process.Start(start)!);

    private static async Task WaitForExitAsync(Process process)
    {
        using (process)
            await process.WaitForExitAsync().ConfigureAwait(false);
    }
}
