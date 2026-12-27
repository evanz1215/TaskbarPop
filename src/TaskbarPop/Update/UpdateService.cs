using System.Diagnostics;
using TaskbarPop.Core;
using TaskbarPop.Host;

namespace TaskbarPop.Update;

/// <summary>各種等待時間；測試版會縮短。</summary>
internal sealed record UpdateTimes
{
    /// <summary>背景程式啟動多久之後才開始。</summary>
    public TimeSpan StartDelay { get; init; } = TimeSpan.FromMinutes(5);

    /// <summary>多久看一次有沒有事要做。</summary>
    public TimeSpan Interval { get; init; } = TimeSpan.FromMinutes(1);

    public TimeSpan CheckEvery { get; init; } = TimeSpan.FromHours(24);

    /// <summary>檢查或下載失敗後多久再試。</summary>
    public TimeSpan RetryAfter { get; init; } = TimeSpan.FromHours(1);

    /// <summary>鍵盤滑鼠閒置多久才安裝。</summary>
    public TimeSpan IdleFor { get; init; } = TimeSpan.FromMinutes(5);
}

/// <summary>
/// 背景程式裡負責更新的部分：什麼時候檢查、下載與安裝，並把結果寫進狀態檔。
/// 一次只做一件事，都在背景執行緒；公開的方法可以在任何執行緒呼叫，不會等。
/// </summary>
internal sealed class UpdateService
{
    private const int MaxFailures = 3;

    // 設定視窗的 FileWatch 要安靜 200 毫秒才會通知，寫得太密就一直不會更新。
    private static readonly TimeSpan ProgressInterval = TimeSpan.FromMilliseconds(500);

    private readonly UpdateClient _client;
    private readonly UpdateFiles _files;
    private readonly string _publicKey;
    private readonly string _currentVersion;
    private readonly UpdateConditions _conditions;
    private readonly Func<ProcessStartInfo, Task> _launch;
    private readonly Action _openSettings;
    private readonly Action<Exception> _log;
    private readonly TimeProvider _clock;
    private readonly UpdateTimes _times;
    private readonly CancellationToken _stop;
    private readonly long _started;

    private readonly Lock _gate = new();
    private Task _work = Task.CompletedTask;
    private bool _busy;
    private bool _wantsCheck;
    private bool _wantsAutomatic;
    // 使用者按了立即更新，還沒裝完。正在自動下載時按，那次下載就變成使用者的。
    private volatile bool _wantsUpdate;
    private CancellationTokenSource? _download;
    private bool _cancelledByUser;

    // 只有正在做事的那個執行緒會改。
    private volatile UpdateState _state = new();
    private bool _loaded;

    /// <param name="currentVersion">執行中的程式的版本。</param>
    /// <param name="launch">啟動安裝檔，啟動不了時丟例外；工作在安裝檔結束時完成。</param>
    /// <param name="openSettings">由「立即更新」開始的安裝有結果了，要打開設定視窗。在背景執行緒呼叫。</param>
    /// <param name="log">連不上網路以外的意外。</param>
    /// <param name="stop">程式要結束了：停下來，不再寫狀態。</param>
    public UpdateService(
        UpdateClient client, UpdateFiles files, string publicKey, string currentVersion, UpdateConditions conditions,
        Func<ProcessStartInfo, Task> launch, Action openSettings, Action<Exception> log, CancellationToken stop,
        TimeProvider? clock = null, UpdateTimes? times = null)
    {
        _client = client;
        _files = files;
        _publicKey = publicKey;
        _currentVersion = currentVersion;
        _conditions = conditions;
        _launch = launch;
        _openSettings = openSettings;
        _log = log;
        _stop = stop;
        _clock = clock ?? TimeProvider.System;
        _times = times ?? new UpdateTimes();
        _started = _clock.GetTimestamp();
    }

    /// <summary>執行中的這一份用的；沒有更新功能時是 null，這時完全不連網路。參數和建構式相同。</summary>
    public static UpdateService? ForCurrentUser(Func<bool> isGroupOpen, Func<bool> isSettingsOpen, Action openSettings, CancellationToken stop)
    {
        if (!AppPaths.CanUpdate)
            return null;
        var addresses = UpdateAddresses.Official;
        var conditions = UpdateConditions.ForCurrentUser(isGroupOpen, isSettingsOpen);
        var times = new UpdateTimes();
#if UPDATE_TEST
        if (UpdateTestBuild.Addresses is not { } local)
            return null;
        (addresses, conditions, times) = (local, UpdateTestBuild.Apply(conditions), UpdateTestBuild.Apply(times));
#endif
        var publicKey = UpdateManifest.PublicKey;
        return new UpdateService(
            new UpdateClient(addresses, publicKey), UpdateFiles.ForCurrentUser(), publicKey, UpdateVersion.Current, conditions,
            UpdateInstaller.Launch, openSettings, ErrorLog.Write, stop, times: times);
    }

    /// <summary>目前的狀態；背景程式第一次做事之前是空的。</summary>
    public UpdateState State => _state;

    /// <summary>每隔一段時間看一次，直到程式結束。</summary>
    public async Task RunAsync()
    {
        try
        {
            while (true)
            {
                // 不等它做完：下載途中也要看開關有沒有關掉。
                _ = TickAsync();
                await Task.Delay(_times.Interval, _clock, _stop).ConfigureAwait(false);
            }
        }
        catch (OperationCanceledException) { }
    }

    /// <summary>看一次有沒有事要做；沒有別的事正在做時，回傳的工作在做完後完成。</summary>
    internal Task TickAsync()
    {
        lock (_gate)
        {
            if (!_busy)
            {
                _wantsAutomatic = true;
                return Work();
            }
            if (_download is null)
                return Task.CompletedTask;
        }
        // 正在下載時只看要不要停止自動下載。網路可能在途中換成計量付費的。
        return Task.Run(() =>
        {
            if (!_conditions.IsAutomatic() || _conditions.IsMetered())
                StopDownload(byUser: false);
        });
    }

    /// <summary>使用者按了檢查更新。</summary>
    public Task Check()
    {
        lock (_gate)
        {
            _wantsCheck = true;
            return Work();
        }
    }

    /// <summary>使用者按了立即更新：還沒下載就先下載，好了馬上安裝。</summary>
    public Task UpdateNow()
    {
        lock (_gate)
        {
            if (_state.Status == UpdateStatus.Installing)
                return _work;
            _wantsUpdate = true;
            return Work();
        }
    }

    /// <summary>使用者按了取消。已經在安裝時沒有作用。</summary>
    public void Cancel()
    {
        _wantsUpdate = false;
        StopDownload(byUser: true);
    }

    private void StopDownload(bool byUser)
    {
        lock (_gate)
        {
            if (_download is null || (!byUser && _wantsUpdate))
                return;
            _cancelledByUser |= byUser;
            // 用 CancelAsync：後續的清理不能在按按鈕的執行緒上做。
            _ = _download.CancelAsync();
        }
    }

    // 要在 _gate 裡呼叫。
    private Task Work()
    {
        if (_busy)
            return _work;
        _busy = true;
        return _work = Task.Run(WorkAsync);
    }

    private async Task WorkAsync()
    {
        while (true)
        {
            Func<Task> step;
            lock (_gate)
            {
                if (_stop.IsCancellationRequested || !(_wantsUpdate || _wantsCheck || _wantsAutomatic))
                {
                    _busy = false;
                    return;
                }
                if (_wantsUpdate)
                    step = UpdateAsync;
                else if (_wantsCheck)
                    (_wantsCheck, step) = (false, () => CheckAsync(automatic: false));
                else
                    (_wantsAutomatic, step) = (false, AutomaticAsync);
            }
            try
            {
                Load();
                await step().ConfigureAwait(false);
            }
            catch (OperationCanceledException) when (_stop.IsCancellationRequested) { }
            catch (Exception ex)
            {
                _wantsUpdate = false;
                _log(ex);
            }
        }
    }

    /// <summary>第一次做事時讀上次的狀態，並確認上次的安裝有沒有成功。</summary>
    private void Load()
    {
        if (_loaded)
            return;
        _loaded = true;
        var saved = ReadState();
        // 檔案可能被改過，簽章不對就整份不相信。
        var state = saved.Manifest is { } signed && !signed.IsSigned(_publicKey) ? new UpdateState() : saved.WithoutWork();
        var incomplete = _files.IsInstallIncomplete;
        if (state.Manifest is { } manifest)
        {
            var reached = !UpdateVersion.IsNewer(manifest.Version, _currentVersion);
            // 不是由這裡開始的安裝也可能已經換到這一版，例如使用者自己執行了安裝檔。
            if (reached && !(incomplete && state.Status is UpdateStatus.Installing or UpdateStatus.InstallFailed))
                state = UpToDate(state.LastChecked);
            else if (state.Status == UpdateStatus.Installing)
                state = InstallFailed(state);
        }
        var openSettings = saved.OpenSettings && saved.Status == UpdateStatus.Installing;
        if (state != saved)
            Save(state);
        else
            _state = state;
        _files.Tidy(_state);
        if (openSettings)
            _openSettings();
    }

    private UpdateState ReadState()
    {
        for (var tries = 0; tries < 20; tries++)
        {
            if (UpdateState.TryRead(_files.State) is { } state)
                return state;
            Thread.Sleep(50);
        }
        return new UpdateState();
    }

    private async Task AutomaticAsync()
    {
        // 剛裝好時安裝檔還開著，每次都再試著刪一次。
        _files.Tidy(_state);
        if (_clock.GetElapsedTime(_started) < _times.StartDelay || !_conditions.IsAutomatic())
            return;
        if (IsCheckDue() && !_conditions.IsMetered())
            await CheckAsync(automatic: true).ConfigureAwait(false);
        // 途中按了立即更新，就改由 UpdateAsync 接著做。
        if (!_wantsUpdate && IsDownloadDue() && _conditions.IsAutomatic() && !_conditions.IsMetered())
            await DownloadAsync().ConfigureAwait(false);
        if (!_wantsUpdate && CanInstallQuietly())
            await InstallAsync(byUser: false).ConfigureAwait(false);
    }

    private async Task UpdateAsync()
    {
        try
        {
            if (_state.Manifest is not { } manifest)
                return;
            var downloaded = _state.Status is UpdateStatus.Ready or UpdateStatus.InstallFailed && File.Exists(_files.Installer(manifest.Version));
            if ((downloaded || await DownloadAsync().ConfigureAwait(false)) && _wantsUpdate)
                await InstallAsync(byUser: true).ConfigureAwait(false);
        }
        finally
        {
            _wantsUpdate = false;
        }
    }

    private bool IsCheckDue() =>
        HasPassed(_state.LastChecked, _times.CheckEvery) && HasPassed(_state.LastFailedCheck, _times.RetryAfter);

    private bool IsDownloadDue() => !_state.WaitsForNextCheck && (_state.Status == UpdateStatus.Available
        || (_state.Status == UpdateStatus.DownloadFailed && HasPassed(_state.LastFailedDownload, _times.RetryAfter)));

    private bool CanInstallQuietly() =>
        _state.Status is UpdateStatus.Ready or UpdateStatus.InstallFailed
        && !_state.WaitsForNextCheck
        && _state.InstallAttempts < MaxFailures
        && _conditions.IsAutomatic()
        && _conditions.IdleTime() >= _times.IdleFor
        && !_conditions.IsFullScreen()
        && !_conditions.IsGroupOpen()
        && !_conditions.IsSettingsOpen();

    /// <summary>沒有這個時間，或它在未來（電腦的時間改過），都算過了。</summary>
    private bool HasPassed(DateTimeOffset? since, TimeSpan time) =>
        since is not { } start || _clock.GetUtcNow() - start is var elapsed && (elapsed < TimeSpan.Zero || elapsed >= time);

    private async Task CheckAsync(bool automatic)
    {
        var before = _state;
        // 已經有新版時畫面維持原樣：那一版還是可以下載或安裝。
        if (before.Manifest is null)
            Save(before with { Status = UpdateStatus.Checking });
        UpdateManifest found;
        try
        {
            found = await _client.GetManifestAsync(_stop).ConfigureAwait(false);
        }
        catch (Exception ex) when (!_stop.IsCancellationRequested)
        {
            LogUnlessNetwork(ex);
            Save(before with
            {
                Status = before.Manifest is null ? UpdateStatus.CheckFailed : before.Status,
                LastFailedCheck = _clock.GetUtcNow(),
            });
            return;
        }
        Save(AfterCheck(before, found, automatic) with { LastChecked = _clock.GetUtcNow(), LastFailedCheck = null });
        _files.Tidy(_state);
    }

    private UpdateState AfterCheck(UpdateState before, UpdateManifest found, bool automatic)
    {
        var sameVersion = before.Version == found.Version;
        // 已經是這一版，但是上次沒有裝完，要再裝一次才會好。
        var unfinished = sameVersion && before.Status == UpdateStatus.InstallFailed && _files.IsInstallIncomplete;
        if (!UpdateVersion.IsNewer(found.Version, _currentVersion) && !unfinished)
            return UpToDate(null);
        var next = found == before.Manifest
            ? before
            : (sameVersion ? before : new UpdateState()) with { Status = UpdateStatus.Available, Manifest = found };
        return automatic && next.WaitsForNextCheck
            ? next with { WaitsForNextCheck = false, DownloadFailures = 0, LastFailedDownload = null }
            : next;
    }

    /// <summary>下載目前這一版，回傳有沒有成功。</summary>
    private async Task<bool> DownloadAsync()
    {
        var before = _state;
        var manifest = before.Manifest!;
        var path = _files.Installer(manifest.Version);
        var cancel = new CancellationTokenSource();
        lock (_gate)
        {
            _download = cancel;
            _cancelledByUser = false;
        }
        using var stopping = _stop.Register(cancel.Cancel);
        Save(before with { Status = UpdateStatus.Downloading, Percent = 0 });
        var reported = _clock.GetTimestamp();

        void Report(long total)
        {
            if (_clock.GetElapsedTime(reported) < ProgressInterval)
                return;
            reported = _clock.GetTimestamp();
            if (!_wantsUpdate && !_conditions.IsAutomatic())
                StopDownload(byUser: false);
            var percent = (int)(total * 100 / manifest.Size);
            if (percent > _state.Percent)
                Save(_state with { Percent = percent }, isProgress: true);
        }

        Exception? problem = null;
        try
        {
            await _client.DownloadAsync(manifest, path, Report, cancel.Token).ConfigureAwait(false);
        }
        catch (Exception ex)
        {
            problem = ex;
        }
        bool cancelled, byUser;
        lock (_gate)
        {
            _download = null;
            (cancelled, byUser) = (cancel.IsCancellationRequested, _cancelledByUser);
        }
        _stop.ThrowIfCancellationRequested();
        if (cancelled)
        {
            // 可能剛好下載完才按取消。
            UpdateFiles.TryDelete(path);
            Save(before with { Status = UpdateStatus.Available, WaitsForNextCheck = before.WaitsForNextCheck || byUser });
            return false;
        }
        if (problem is not null)
        {
            LogUnlessNetwork(problem);
            // 自動下載途中才按立即更新的，也不要立刻再下載一次。
            _wantsUpdate = false;
            Save(DownloadFailed(before));
            return false;
        }
        Save(before with
        {
            Status = UpdateStatus.Ready, Percent = 0, DownloadFailures = 0, LastFailedDownload = null, WaitsForNextCheck = false,
        });
        return true;
    }

    /// <summary>再核對一次安裝檔並啟動它。成功的話這個程式會被安裝檔結束，所以等到它結束就是失敗。</summary>
    private async Task InstallAsync(bool byUser)
    {
        var manifest = _state.Manifest!;
        var path = _files.Installer(manifest.Version);
        Task exited;
        try
        {
            // 啟動之前一直開著，核對過的檔案才不會被換掉。
            using var file = SafeFile.RetryWhileBusy(() => new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read));
            if (!manifest.IsSigned(_publicKey) || !manifest.Matches(file))
                throw new InvalidDataException("The downloaded installer does not match the manifest.");
            // 核對要花一點時間，這段時間使用者可能回來了，或按了取消。
            if (byUser ? !_wantsUpdate : !CanInstallQuietly())
                return;
            var installing = _state with
            {
                Status = UpdateStatus.Installing, InstallAttempts = _state.InstallAttempts + 1, OpenSettings = byUser,
            };
            // 沒有寫進去就不能安裝：新版啟動時會不知道要確認。
            installing.Write(_files.State);
            _state = installing;
            exited = _launch(UpdateInstaller.StartInfo(path, _files));
        }
        catch (Exception ex) when (ex is InvalidDataException or FileNotFoundException or DirectoryNotFoundException)
        {
            // 檔案不見或被改過，要重新下載。
            _log(ex);
            UpdateFiles.TryDelete(path);
            Save(DownloadFailed(_state));
            return;
        }
        catch (Exception ex)
        {
            _log(ex);
            FinishFailedInstall(byUser);
            return;
        }
        await exited.WaitAsync(_stop).ConfigureAwait(false);
        FinishFailedInstall(byUser);
    }

    private void FinishFailedInstall(bool byUser)
    {
        Save(InstallFailed(_state));
        if (byUser)
            _openSettings();
    }

    private static UpdateState UpToDate(DateTimeOffset? lastChecked) => new() { Status = UpdateStatus.UpToDate, LastChecked = lastChecked };

    private static UpdateState InstallFailed(UpdateState state) =>
        state with { Status = UpdateStatus.InstallFailed, WaitsForNextCheck = true, OpenSettings = false };

    private UpdateState DownloadFailed(UpdateState state) => state with
    {
        Status = UpdateStatus.DownloadFailed,
        Percent = 0,
        DownloadFailures = state.DownloadFailures + 1,
        LastFailedDownload = _clock.GetUtcNow(),
        WaitsForNextCheck = state.WaitsForNextCheck || state.DownloadFailures + 1 >= MaxFailures,
    };

    /// <param name="isProgress">只是下載進度：寫不進去就等下一次，不能為了它停下來等。</param>
    private void Save(UpdateState state, bool isProgress = false)
    {
        _state = state;
        try
        {
            state.Write(_files.State, waits: !isProgress);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            if (!isProgress)
                _log(ex);
        }
    }

    private void LogUnlessNetwork(Exception ex)
    {
        if (ex is not UpdateNetworkException)
            _log(ex);
    }
}
