using System.Diagnostics;
using System.Text.Json;
using System.Text.Json.Serialization;
using TaskbarPop.Core;

namespace TaskbarPop.Update;

internal enum UpdateStatus
{
    /// <summary>沒檢查過。</summary>
    None,
    UpToDate,
    Checking,
    /// <summary>有新版，還沒下載。</summary>
    Available,
    Downloading,
    /// <summary>已下載，還沒安裝。</summary>
    Ready,
    Installing,
    CheckFailed,
    DownloadFailed,
    InstallFailed,
}

/// <summary>updates\state.json 的內容。只有背景程式會寫，設定視窗只讀。</summary>
internal sealed record UpdateState
{
    public UpdateStatus Status { get; init; }

    /// <summary>有新版時整份留著，安裝前才能重新驗簽章。</summary>
    public UpdateManifest? Manifest { get; init; }

    /// <summary>下載了百分之幾，下載中才有意義。</summary>
    public int Percent { get; init; }

    /// <summary>上次成功檢查的時間。</summary>
    public DateTimeOffset? LastChecked { get; init; }

    /// <summary>上次檢查失敗的時間；之後成功過就是 null。</summary>
    public DateTimeOffset? LastFailedCheck { get; init; }

    /// <summary>這一版連續下載失敗幾次。</summary>
    public int DownloadFailures { get; init; }

    public DateTimeOffset? LastFailedDownload { get; init; }

    /// <summary>這一版啟動過幾次安裝檔。</summary>
    public int InstallAttempts { get; init; }

    /// <summary>這一版要等下一次 24 小時的檢查，才會再自動下載或安裝。</summary>
    public bool WaitsForNextCheck { get; init; }

    /// <summary>裝完要不要打開設定視窗。</summary>
    public bool OpenSettings { get; init; }

    /// <summary>寫的程序。</summary>
    public int ProcessId { get; init; }

    [JsonIgnore]
    public string? Version => Manifest?.Version;

    /// <summary>檔案不存在或壞掉時當成沒有；檔案在而暫時讀不到時回 null。</summary>
    public static UpdateState? TryRead(string path)
    {
        try
        {
            var content = SafeFile.ReadOrNull(path);
            var state = content is null ? null : JsonSerializer.Deserialize<UpdateState>(content, UpdateManifest.Json);
            return state is { IsWellFormed: true } ? state : new UpdateState();
        }
        catch (Exception ex) when (ex is JsonException or InvalidOperationException or NotSupportedException)
        {
            return new UpdateState();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return null;
        }
    }

    /// <summary>
    /// 給設定視窗用：寫的程序已經不在時，檢查中與下載中當成沒有在做；安裝中要等安裝檔也結束了，才看有沒有裝好。
    /// 參數都是測試用的，預設是這台電腦實際的情況。
    /// </summary>
    /// <param name="isRunning">這個編號的程序還在，而且是同一個程式。</param>
    /// <param name="isSetupRunning">安裝檔正在執行。</param>
    /// <param name="isInstallIncomplete">有安裝檔留下的舊程式。</param>
    /// <param name="currentVersion">執行中的程式的版本。</param>
    public UpdateState IfWriterIsGone(
        Func<int, bool>? isRunning = null, Func<bool>? isSetupRunning = null, Func<bool>? isInstallIncomplete = null, string? currentVersion = null)
    {
        if (Status is not (UpdateStatus.Checking or UpdateStatus.Downloading or UpdateStatus.Installing) || (isRunning ?? IsRunning)(ProcessId))
            return this;
        if (Status != UpdateStatus.Installing)
            return WithoutWork();
        // 安裝檔結束前還會刪舊程式，所以要先確定它不在了，再看舊程式。
        if ((isSetupRunning ?? UpdateInstaller.IsRunning)())
            return this;
        return AfterInstall(currentVersion ?? UpdateVersion.Current, (isInstallIncomplete ?? (() => UpdateFiles.ForCurrentUser().IsInstallIncomplete))());
    }

    /// <summary>照執行中的版本與有沒有留下舊程式，判斷上次的安裝有沒有裝好。</summary>
    /// <param name="isIncomplete">安裝檔留下的舊程式還在。</param>
    public UpdateState AfterInstall(string currentVersion, bool isIncomplete)
    {
        if (Manifest is null)
            return this;
        var reached = !UpdateVersion.IsNewer(Manifest.Version, currentVersion);
        // 不是由背景程式開始的安裝也可能已經換到這一版，例如使用者自己執行了安裝檔。
        if (reached && !(isIncomplete && Status is UpdateStatus.Installing or UpdateStatus.InstallFailed))
            return UpToDate(LastChecked);
        return Status == UpdateStatus.Installing ? WithFailedInstall() : this;
    }

    public static UpdateState UpToDate(DateTimeOffset? lastChecked) => new() { Status = UpdateStatus.UpToDate, LastChecked = lastChecked };

    public UpdateState WithFailedInstall() => this with { Status = UpdateStatus.InstallFailed, WaitsForNextCheck = true, OpenSettings = false };

    /// <summary>檢查中與下載中換成還沒開始做的狀態。</summary>
    public UpdateState WithoutWork() => Status is not (UpdateStatus.Checking or UpdateStatus.Downloading) ? this : this with
    {
        Status = Manifest is not null ? UpdateStatus.Available : LastChecked is null ? UpdateStatus.None : UpdateStatus.UpToDate,
        Percent = 0,
    };

    /// <summary>寫不進去時丟 IOException 或 UnauthorizedAccessException。</summary>
    /// <param name="waits">檔案正被別的程式使用時要不要等一下再試。</param>
    public void Write(string path, bool waits = true)
    {
        var content = JsonSerializer.SerializeToUtf8Bytes(this with { ProcessId = Environment.ProcessId }, UpdateManifest.Json);
        if (!waits)
        {
            SafeFile.Write(path, content);
            return;
        }
        SafeFile.RetryWhileBusy(() =>
        {
            SafeFile.Write(path, content);
            return true;
        });
    }

    private bool IsWellFormed =>
        Percent is >= 0 and <= 100
        // 只有成功檢查過，才會知道有沒有新版。
        && (LastChecked is not null || Status is UpdateStatus.None or UpdateStatus.Checking or UpdateStatus.CheckFailed)
        && (Manifest is null
            ? Status is UpdateStatus.None or UpdateStatus.UpToDate or UpdateStatus.Checking or UpdateStatus.CheckFailed
            : Manifest.IsWellFormed);

    private static bool IsRunning(int processId)
    {
        try
        {
            using var process = Process.GetProcessById(processId);
            using var self = Process.GetCurrentProcess();
            // 編號可能已經給了別的程式。
            return process.ProcessName == self.ProcessName;
        }
        catch (Exception ex) when (ex is ArgumentException or InvalidOperationException)
        {
            return false;
        }
    }
}
