using System.Collections.Concurrent;
using System.ComponentModel;
using System.Diagnostics;
using System.Net;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text;
using TaskbarPop.Update;

namespace TaskbarPop.Tests;

/// <summary>
/// FakeClock 不管現在是幾點，而且每 100 毫秒停一步，走不了好幾天；這一個連日期一起假造，一次跳到指定的時間。
/// </summary>
internal sealed class UpdateClock : TimeProvider
{
    private readonly Lock _gate = new();
    private readonly List<Timer> _timers = [];
    private DateTimeOffset _now = new(2026, 12, 27, 8, 0, 0, TimeSpan.Zero);

    public bool HasTimer
    {
        get { lock (_gate) return _timers.Count > 0; }
    }

    public override long TimestampFrequency => TimeSpan.TicksPerSecond;

    public override long GetTimestamp() => GetUtcNow().Ticks;

    public override DateTimeOffset GetUtcNow()
    {
        lock (_gate)
            return _now;
    }

    public void Advance(TimeSpan time)
    {
        List<Timer> due;
        lock (_gate)
        {
            _now += time;
            due = [.. _timers.Where(t => t.Due <= _now)];
            _timers.RemoveAll(due.Contains);
        }
        due.ForEach(t => t.Fire());
    }

    public override ITimer CreateTimer(TimerCallback callback, object? state, TimeSpan dueTime, TimeSpan period)
    {
        var timer = new Timer(this, () => callback(state));
        timer.Change(dueTime, period);
        return timer;
    }

    private sealed class Timer(UpdateClock clock, Action fire) : ITimer
    {
        public DateTimeOffset Due { get; private set; }

        public void Fire() => fire();

        public bool Change(TimeSpan dueTime, TimeSpan period)
        {
            Assert.Equal(Timeout.InfiniteTimeSpan, period);
            lock (clock._gate)
            {
                clock._timers.Remove(this);
                if (dueTime != Timeout.InfiniteTimeSpan)
                {
                    Due = clock._now + dueTime;
                    clock._timers.Add(this);
                }
            }
            return true;
        }

        public void Dispose()
        {
            lock (clock._gate)
                clock._timers.Remove(this);
        }

        public ValueTask DisposeAsync()
        {
            Dispose();
            return ValueTask.CompletedTask;
        }
    }
}

public sealed class UpdateServiceTests : IDisposable
{
    private static readonly byte[] Installer = RandomNumberGenerator.GetBytes(1024 * 1024);
    private static readonly TimeSpan Minute = TimeSpan.FromMinutes(1);
    private static readonly TimeSpan Hour = TimeSpan.FromHours(1);

    private readonly TempFolder _temp = new();
    private readonly UpdateKey _key = new();
    private readonly UpdateClock _clock = new();
    private readonly UpdateFiles _files;
    private readonly FakeWeb _web;
    private readonly ConcurrentQueue<Exception> _errors = [];
    private readonly ConcurrentQueue<ProcessStartInfo> _launches = [];
    private CancellationTokenSource _stop = new();
    private UpdateService _service;

    // 網路上的內容與電腦的情況，各個測試自己改。預設是有新版、可以下載，但是有人在用電腦。
    private string _manifest;
    private Func<HttpResponseMessage> _download = () => FakeWeb.Ok(Installer);
    private Func<ProcessStartInfo, Task> _launch = _ => Task.CompletedTask;
    private volatile bool _automatic = true;
    private volatile bool _metered, _fullScreen, _groupOpen, _settingsOpen;
    private TimeSpan _idle = TimeSpan.Zero;
    private int _settingsShown;

    public UpdateServiceTests()
    {
        _files = new UpdateFiles(_temp.File("updates"), _temp.File("app-old"));
        _manifest = UpdateKey.Json(_key.Sign("1.1.0", Installer));
        _web = new FakeWeb(address => address.AbsolutePath.EndsWith(".json")
            ? _manifest == "" ? new HttpResponseMessage(HttpStatusCode.NotFound) : FakeWeb.Ok(Encoding.UTF8.GetBytes(_manifest))
            : _download());
        _service = Create("1.0.0");
    }

    private int Checks => _web.Requests.Count(a => a.AbsolutePath.EndsWith(".json"));
    private int Downloads => _web.Requests.Count(a => a.AbsolutePath.EndsWith(".exe"));
    private string InstallerPath => _files.Installer("1.1.0");
    private UpdateState Saved => UpdateState.TryRead(_files.State)!;

    public void Dispose()
    {
        _stop.Cancel();
        _key.Dispose();
        _temp.Dispose();
    }

    private UpdateService Create(string currentVersion) => new(
        new UpdateClient(UpdateAddresses.Official, _key.PublicKey, () => _web), _files, _key.PublicKey, currentVersion,
        new UpdateConditions(() => _automatic, () => _metered, () => _idle, () => _fullScreen, () => _groupOpen, () => _settingsOpen),
        start =>
        {
            // 測試在另一個執行緒等 _launches，所以 _launch 做完才能放進去。
            try { return _launch(start); }
            finally { _launches.Enqueue(start); }
        },
        () => Interlocked.Increment(ref _settingsShown), _errors.Enqueue, _stop.Token, _clock);

    /// <summary>背景程式結束，再啟動一次。</summary>
    private void Restart(string currentVersion = "1.0.0")
    {
        _stop.Cancel();
        _stop = new CancellationTokenSource();
        _service = Create(currentVersion);
    }

    private Task TickAfter(TimeSpan time)
    {
        _clock.Advance(time);
        return _service.TickAsync();
    }

    /// <summary>時間到了的第一次，之後每次前進的時間就是距離第一次檢查多久。</summary>
    private Task FirstTick() => TickAfter(5 * Minute);

    private static async Task Until(Func<bool> condition, string what)
    {
        var waiting = Stopwatch.StartNew();
        while (!condition())
        {
            Assert.True(waiting.Elapsed < TimeSpan.FromSeconds(10), $"等不到：{what}");
            await Task.Delay(10);
        }
    }

    /// <summary>下載到一半就停在那裡，直到取消。</summary>
    private static HttpResponseMessage Stuck() => FakeWeb.Ok(new SlowStream(Installer, 100_000,
        (sent, cancel) => sent < 500_000 ? Task.CompletedTask : Task.Delay(Timeout.Infinite, cancel)));

    private static HttpResponseMessage Unreachable() => throw new HttpRequestException("no network");

    /// <summary>安裝檔啟動後，背景程式被它結束。</summary>
    private async Task InstallAndExit(bool byUser)
    {
        _launch = _ => new TaskCompletionSource().Task;
        _idle = 5 * Minute;
        var work = byUser ? _service.UpdateNow() : FirstTick();
        await Until(() => !_launches.IsEmpty, "啟動安裝檔");
        await Until(() => _service.State.Status == UpdateStatus.Installing, "安裝中");
        _stop.Cancel();
        await work;
        Assert.Equal(UpdateStatus.Installing, Saved.Status);
        Assert.Equal(1, Saved.InstallAttempts);
        _idle = TimeSpan.Zero;
    }

    [Fact]
    public async Task Nothing_is_online_in_the_first_five_minutes()
    {
        await _service.TickAsync();
        await TickAfter(TimeSpan.FromSeconds(299));
        Assert.Empty(_web.Requests);

        await TickAfter(TimeSpan.FromSeconds(1));

        Assert.Equal((1, 1), (Checks, Downloads));
        Assert.Equal(UpdateStatus.Ready, Saved.Status);
        Assert.Equal("1.1.0", Saved.Version);
        Assert.Equal(_clock.GetUtcNow(), Saved.LastChecked);
        Assert.Equal(Installer, File.ReadAllBytes(InstallerPath));
        Assert.Empty(_errors);
    }

    [Fact]
    public async Task It_looks_every_minute_by_itself()
    {
        var running = _service.RunAsync();
        for (var minute = 1; minute <= 5; minute++)
        {
            await Until(() => _clock.HasTimer, "下一次");
            Assert.Empty(_web.Requests);
            _clock.Advance(Minute);
        }

        // 上一次還沒做完時會跳過這一次，所以時間要繼續走。
        await Until(() =>
        {
            _clock.Advance(Minute);
            return _service.State.Status == UpdateStatus.Ready;
        }, "下載好");
        _stop.Cancel();
        await running.WaitAsync(TimeSpan.FromSeconds(10));
        Assert.Equal((1, 1), (Checks, Downloads));
    }

    [Fact]
    public async Task Next_check_is_24_hours_after_the_last_success_even_after_a_restart()
    {
        _manifest = UpdateKey.Json(_key.Sign("1.0.0", Installer));
        await FirstTick();
        Assert.Equal(UpdateStatus.UpToDate, Saved.Status);

        await TickAfter(23 * Hour);
        Restart();
        await TickAfter(59 * Minute);
        Assert.Equal(1, Checks);

        await TickAfter(Minute);
        Assert.Equal((2, 0), (Checks, Downloads));
    }

    [Fact]
    public async Task Last_check_in_the_future_does_not_stop_checking()
    {
        new UpdateState { Status = UpdateStatus.UpToDate, LastChecked = _clock.GetUtcNow().AddYears(1) }.Write(_files.State);

        await FirstTick();

        Assert.Equal(1, Checks);
        Assert.Equal(_clock.GetUtcNow(), Saved.LastChecked);
    }

    [Fact]
    public async Task Failed_check_is_tried_again_after_an_hour()
    {
        _manifest = "";
        await FirstTick();
        Assert.Equal(UpdateStatus.CheckFailed, Saved.Status);

        await TickAfter(59 * Minute);
        Assert.Equal(1, Checks);

        await TickAfter(Minute);
        Assert.Equal(2, Checks);
        // 連不上網路不是意外。
        Assert.Empty(_errors);
    }

    [Fact]
    public async Task Failed_check_does_not_hide_the_downloaded_version()
    {
        await FirstTick();
        _manifest = "";

        await TickAfter(24 * Hour);

        Assert.Equal((2, UpdateStatus.Ready), (Checks, Saved.Status));
        Assert.True(File.Exists(InstallerPath));
    }

    [Theory]
    [InlineData(true, true)]
    [InlineData(false, false)]
    [InlineData(false, true)]
    public async Task Off_or_metered_goes_online_only_when_asked(bool automatic, bool metered)
    {
        (_automatic, _metered) = (automatic, metered);
        await FirstTick();
        for (var hour = 0; hour < 50; hour++)
            await TickAfter(Hour);
        Assert.Empty(_web.Requests);

        await _service.Check();
        Assert.Equal((1, 0), (Checks, Downloads));
        Assert.Equal((UpdateStatus.Available, "1.1.0"), (Saved.Status, Saved.Version));

        await TickAfter(Minute);
        Assert.Equal((1, 0), (Checks, Downloads));

        await _service.UpdateNow();
        Assert.Equal((1, 1, 1), (Checks, Downloads, _launches.Count));
    }

    [Fact]
    public async Task Checking_works_right_after_the_start()
    {
        await _service.Check();

        Assert.Equal((1, UpdateStatus.Available), (Checks, Saved.Status));
    }

    [Theory]
    [InlineData("1.1.0", "1.1.1")]
    [InlineData("1048576", "1048577")]
    [InlineData("\"signature\"", "\"other\"")]
    public async Task Changed_manifest_downloads_nothing(string old, string replacement)
    {
        Assert.Contains(old, _manifest);
        _manifest = _manifest.Replace(old, replacement);

        await FirstTick();
        await _service.UpdateNow();

        Assert.Equal((1, 0), (Checks, Downloads));
        Assert.Equal((UpdateStatus.CheckFailed, null), (Saved.Status, Saved.Manifest));
        Assert.IsType<InvalidDataException>(Assert.Single(_errors));
    }

    [Theory]
    [InlineData("one byte less")]
    [InlineData("one byte more")]
    [InlineData("another content")]
    [InlineData("interrupted")]
    [InlineData("http")]
    public async Task Failed_download_leaves_no_file(string what)
    {
        _download = () => what switch
        {
            "one byte less" => FakeWeb.Ok(Installer[..^1]),
            "one byte more" => FakeWeb.Ok([.. Installer, 0]),
            "another content" => FakeWeb.Ok(new byte[Installer.Length]),
            "http" => FakeWeb.Redirect("http://example.test/a.exe"),
            _ => FakeWeb.Ok(new SlowStream(Installer, 100_000,
                (sent, _) => sent < 500_000 ? Task.CompletedTask : throw new IOException("connection lost"))),
        };

        await FirstTick();

        Assert.Equal((UpdateStatus.DownloadFailed, 1), (Saved.Status, Saved.DownloadFailures));
        Assert.Equal([_files.State], Directory.GetFiles(_files.Folder));
        Assert.Equal(what == "interrupted" ? 0 : 1, _errors.Count);
    }

    [Fact]
    public async Task Failed_download_is_tried_again_after_an_hour_and_three_failures_wait_for_the_next_check()
    {
        _download = Unreachable;
        await FirstTick();
        Assert.Equal(1, Downloads);

        await TickAfter(59 * Minute);
        Assert.Equal(1, Downloads);
        await TickAfter(Minute);
        Assert.Equal(2, Downloads);
        await TickAfter(Hour);
        Assert.Equal(3, Downloads);

        for (var hour = 3; hour <= 23; hour++)
            await TickAfter(Hour);
        Assert.Equal((1, 3), (Checks, Downloads));
        await TickAfter(59 * Minute);
        Assert.Equal((1, 3), (Checks, Downloads));

        _download = () => FakeWeb.Ok(Installer);
        await TickAfter(Minute);
        Assert.Equal((2, 4), (Checks, Downloads));
        Assert.Equal((UpdateStatus.Ready, 0), (Saved.Status, Saved.DownloadFailures));
        Assert.Empty(_errors);
    }

    [Fact]
    public async Task Newer_version_does_not_wait_because_of_the_old_one()
    {
        _download = Unreachable;
        await FirstTick();
        await TickAfter(Hour);
        await TickAfter(Hour);
        Assert.True(Saved.WaitsForNextCheck);

        _manifest = UpdateKey.Json(_key.Sign("1.2.0", Installer));
        await _service.Check();

        Assert.Equal(("1.2.0", 0, false), (Saved.Version, Saved.DownloadFailures, Saved.WaitsForNextCheck));
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task Cancelled_download_waits_for_the_next_check(bool byUser)
    {
        _download = Stuck;
        _automatic = !byUser;
        await _service.Check();
        var work = byUser ? _service.UpdateNow() : FirstTick();
        await Until(() => File.Exists(InstallerPath + ".part"), "開始下載");
        Assert.Equal(UpdateStatus.Downloading, Saved.Status);

        _service.Cancel();
        await work.WaitAsync(TimeSpan.FromSeconds(10));

        Assert.Equal(UpdateStatus.Available, Saved.Status);
        Assert.Equal([_files.State], Directory.GetFiles(_files.Folder));
        _automatic = true;
        _download = () => FakeWeb.Ok(Installer);
        await TickAfter(5 * Minute);
        Restart();
        for (var hour = 0; hour < 23; hour++)
            await TickAfter(Hour);
        Assert.Equal((1, 1), (Checks, Downloads));

        await TickAfter(Hour);
        Assert.Equal((2, 2), (Checks, Downloads));
        Assert.Empty(_launches);
        Assert.Empty(_errors);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task Automatic_download_stops_when_it_is_switched_off_or_metered(bool switchedOff)
    {
        _download = Stuck;
        var work = FirstTick();
        await Until(() => File.Exists(InstallerPath + ".part"), "開始下載");
        await TickAfter(Minute);
        Assert.False(work.IsCompleted);

        if (switchedOff)
            _automatic = false;
        else
            _metered = true;
        await TickAfter(Minute);
        await work.WaitAsync(TimeSpan.FromSeconds(10));

        Assert.Equal((UpdateStatus.Available, 0, false), (Saved.Status, Saved.DownloadFailures, Saved.WaitsForNextCheck));
        Assert.Equal([_files.State], Directory.GetFiles(_files.Folder));
        // 再打開就繼續，不用等到隔天。
        (_automatic, _metered) = (true, false);
        _download = () => FakeWeb.Ok(Installer);
        await TickAfter(Minute);
        Assert.Equal(UpdateStatus.Ready, Saved.Status);
    }

    [Fact]
    public async Task Switching_off_is_noticed_while_data_is_still_coming()
    {
        _download = () => FakeWeb.Ok(new SlowStream(Installer, 10_000, (sent, cancel) =>
        {
            cancel.ThrowIfCancellationRequested();
            _clock.Advance(TimeSpan.FromSeconds(1));
            if (sent >= 100_000)
                _automatic = false;
            return Task.Delay(1, cancel);
        }));

        await FirstTick();

        Assert.Equal(UpdateStatus.Available, Saved.Status);
        Assert.False(File.Exists(InstallerPath));
    }

    [Fact]
    public async Task Pressing_update_during_an_automatic_download_makes_it_the_users()
    {
        var more = new TaskCompletionSource();
        _download = () => FakeWeb.Ok(new SlowStream(Installer, 100_000, (sent, _) => sent < 500_000 ? Task.CompletedTask : more.Task));
        var work = FirstTick();
        await Until(() => File.Exists(InstallerPath + ".part"), "開始下載");

        _ = _service.UpdateNow();
        _automatic = false;
        await TickAfter(Minute);
        more.SetResult();
        await work.WaitAsync(TimeSpan.FromSeconds(10));

        // 有人在用電腦也照樣安裝，而且沒有再下載一次。
        Assert.Equal((1, 1), (Downloads, _launches.Count));
    }

    [Theory]
    [InlineData(200, 3)]
    [InlineData(10_000, 1)]
    public async Task Progress_is_written_at_most_every_percent_and_every_half_second(int millisecondsPerPercent, int step)
    {
        List<int> written = [];
        _download = () => FakeWeb.Ok(new SlowStream(Installer, Installer.Length / 100 + 1, (_, _) =>
        {
            if (Saved.Percent is var percent && (written.Count == 0 || written[^1] != percent))
                written.Add(percent);
            _clock.Advance(TimeSpan.FromMilliseconds(millisecondsPerPercent));
            return Task.CompletedTask;
        }));

        await FirstTick();

        Assert.Equal(0, written[0]);
        Assert.InRange(written[^1], 90, 100);
        Assert.All(written.Zip(written.Skip(1)), pair => Assert.InRange(pair.Second - pair.First, step, 10));
        Assert.Equal(UpdateStatus.Ready, Saved.Status);
    }

    [Theory]
    [InlineData("idle")]
    [InlineData("full screen")]
    [InlineData("group")]
    [InlineData("settings")]
    [InlineData("off")]
    public async Task Nothing_is_installed_while_the_computer_is_in_use(string reason)
    {
        var exited = new TaskCompletionSource();
        var (denied, onDisk) = (false, new UpdateState());
        _launch = start =>
        {
            // 從核對完到啟動，別人都不能改這個檔案。
            denied = Record.Exception(() => File.WriteAllText(start.FileName, "x")) is IOException;
            onDisk = Saved;
            return exited.Task;
        };
        await FirstTick();
        _idle = reason == "idle" ? TimeSpan.FromSeconds(299) : 5 * Minute;
        _fullScreen = reason == "full screen";
        _groupOpen = reason == "group";
        _settingsOpen = reason == "settings";
        _automatic = reason != "off";

        await TickAfter(Minute);
        await TickAfter(Minute);
        Assert.Empty(_launches);
        Assert.Equal(UpdateStatus.Ready, Saved.Status);

        (_idle, _fullScreen, _groupOpen, _settingsOpen, _automatic) = (5 * Minute, false, false, false, true);
        var work = TickAfter(Minute);
        await Until(() => !_launches.IsEmpty, "啟動安裝檔");
        await TickAfter(Minute);
        await TickAfter(Minute);

        var start = Assert.Single(_launches);
        Assert.Equal(InstallerPath, start.FileName);
        Assert.Equal(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", $"/LOG={_files.InstallLog}"], start.ArgumentList);
        Assert.Equal(_files.Folder, start.WorkingDirectory);
        Assert.True(denied);
        Assert.Equal((UpdateStatus.Installing, "1.1.0", 1, false), (onDisk.Status, onDisk.Version, onDisk.InstallAttempts, onDisk.OpenSettings));

        // 安裝檔結束了，但是這個程式還在。
        exited.SetResult();
        await work.WaitAsync(TimeSpan.FromSeconds(10));
        Assert.Equal((UpdateStatus.InstallFailed, 0), (Saved.Status, _settingsShown));
        Assert.Empty(_errors);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task New_version_confirms_the_install_and_cleans_up(bool byUser)
    {
        if (byUser)
            await _service.Check();
        await InstallAndExit(byUser);
        File.WriteAllText(_files.InstallLog, "");
        var lastChecked = Saved.LastChecked;

        Restart("1.1.0");
        await _service.TickAsync();

        Assert.Equal(new UpdateState { Status = UpdateStatus.UpToDate, LastChecked = lastChecked, ProcessId = Environment.ProcessId }, Saved);
        Assert.Equal([_files.State], Directory.GetFiles(_files.Folder));
        await TickAfter(Minute);
        Assert.Equal(byUser ? 1 : 0, _settingsShown);
        Assert.Empty(_errors);
    }

    [Theory]
    [InlineData("1.1.0", true)]
    [InlineData("1.0.0", false)]
    [InlineData("1.0.0", true)]
    public async Task Old_version_or_leftover_old_app_means_it_failed(string runningVersion, bool oldAppExists)
    {
        await _service.Check();
        await InstallAndExit(byUser: true);
        if (oldAppExists)
            Directory.CreateDirectory(_temp.File("app-old"));

        Restart(runningVersion);
        await _service.TickAsync();

        Assert.Equal((UpdateStatus.InstallFailed, "1.1.0", 1), (Saved.Status, Saved.Version, Saved.InstallAttempts));
        Assert.Equal(1, _settingsShown);
        Assert.True(File.Exists(InstallerPath));

        // 重新啟動、隔天再檢查，都還是同樣的結果；再裝一次才會好。
        Restart(runningVersion);
        _automatic = false;
        await _service.Check();
        Assert.Equal((UpdateStatus.InstallFailed, 1), (Saved.Status, _settingsShown));
        var work = _service.UpdateNow();
        await Until(() => _launches.Count == 2, "再啟動一次安裝檔");
        // 等它放開安裝檔，暫存資料夾才刪得掉。
        _stop.Cancel();
        await work.WaitAsync(TimeSpan.FromSeconds(10));
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task Setup_that_does_not_start_is_a_failure(bool byUser)
    {
        await FirstTick();
        _launch = _ => throw new Win32Exception(5);
        _idle = 5 * Minute;

        await (byUser ? _service.UpdateNow() : TickAfter(Minute));

        Assert.Equal((UpdateStatus.InstallFailed, 1, false), (Saved.Status, Saved.InstallAttempts, Saved.OpenSettings));
        Assert.Equal(byUser ? 1 : 0, _settingsShown);
        Assert.IsType<Win32Exception>(Assert.Single(_errors));
    }

    [Fact]
    public async Task Files_still_open_are_deleted_a_minute_later_without_an_error()
    {
        await InstallAndExit(byUser: false);
        File.WriteAllText(_files.InstallLog, "");
        Restart("1.1.0");

        using (new HeldFile(InstallerPath, FileShare.Read))
        using (new HeldFile(_files.InstallLog, FileShare.ReadWrite))
        {
            await _service.TickAsync();
            Assert.Equal(UpdateStatus.UpToDate, Saved.Status);
            Assert.True(File.Exists(InstallerPath));
            Assert.True(File.Exists(_files.InstallLog));
        }
        await TickAfter(Minute);

        Assert.Equal([_files.State], Directory.GetFiles(_files.Folder));
        Assert.Empty(_errors);
    }

    [Fact]
    public async Task Failed_install_waits_for_the_next_check_and_stops_after_three()
    {
        _idle = 5 * Minute;
        await FirstTick();
        Assert.Equal((UpdateStatus.InstallFailed, 1), (Saved.Status, _launches.Count));

        for (var hour = 1; hour <= 23; hour++)
            await TickAfter(Hour);
        Assert.Equal((1, 1), (Checks, _launches.Count));
        await TickAfter(Hour);
        Assert.Equal((2, 2), (Checks, _launches.Count));
        await TickAfter(24 * Hour);
        Assert.Equal((3, 3), (Checks, _launches.Count));

        await TickAfter(24 * Hour);
        await TickAfter(24 * Hour);
        Assert.Equal((5, 3), (Checks, _launches.Count));
        Assert.Equal((UpdateStatus.InstallFailed, 3), (Saved.Status, Saved.InstallAttempts));

        await _service.UpdateNow();
        Assert.Equal((4, 1), (_launches.Count, Downloads));
    }

    [Fact]
    public async Task Downloaded_installer_is_installed_after_a_restart()
    {
        await FirstTick();
        Restart();
        _idle = 5 * Minute;

        await TickAfter(5 * Minute);

        Assert.Equal((1, 1), (Downloads, _launches.Count));
    }

    [Fact]
    public async Task Changed_installer_is_rejected_after_a_restart()
    {
        await FirstTick();
        var content = File.ReadAllBytes(InstallerPath);
        content[1000] ^= 1;
        File.WriteAllBytes(InstallerPath, content);
        Restart();
        _idle = 5 * Minute;

        await TickAfter(5 * Minute);

        Assert.Empty(_launches);
        Assert.Equal(UpdateStatus.DownloadFailed, Saved.Status);
        Assert.False(File.Exists(InstallerPath));
        Assert.IsType<InvalidDataException>(Assert.Single(_errors));
    }

    [Theory]
    [InlineData("version")]
    [InlineData("size")]
    [InlineData("sha256")]
    [InlineData("signature")]
    public async Task Changed_manifest_in_the_state_file_is_rejected_after_a_restart(string field)
    {
        await FirstTick();
        // 連安裝檔一起換掉，只有簽章看得出來。
        byte[] other = [.. Installer, 1];
        using var key = new UpdateKey();
        var good = Saved.Manifest!;
        var bad = field switch
        {
            "version" => good with { Version = "1.2.0" },
            "size" => good with { Size = other.Length },
            "sha256" => good with { Sha256 = Convert.ToHexStringLower(SHA256.HashData(other)) },
            _ => key.Sign("1.1.0", other),
        };
        File.WriteAllBytes(_files.Installer(bad.Version), field == "version" ? Installer : other);
        (Saved with { Manifest = bad }).Write(_files.State);
        Restart();
        _idle = 5 * Minute;

        await _service.UpdateNow();

        Assert.Empty(_launches);
        Assert.Equal((UpdateStatus.None, null), (Saved.Status, Saved.Manifest));
        Assert.Equal([_files.State], Directory.GetFiles(_files.Folder));
    }

    [Theory]
    [InlineData("")]
    [InlineData("null")]
    [InlineData("{ \"status\": \"installing\" }")]
    [InlineData("{ \"status\": \"ready\", \"manifest\": 5 }")]
    public async Task Broken_state_file_is_replaced(string content)
    {
        Directory.CreateDirectory(_files.Folder);
        File.WriteAllText(_files.State, content);

        await FirstTick();

        Assert.Equal((UpdateStatus.Ready, 1), (Saved.Status, Downloads));
        Assert.Empty(_errors);
    }

    [Fact]
    public async Task Download_interrupted_by_a_shutdown_starts_over()
    {
        _download = Stuck;
        var work = FirstTick();
        await Until(() => File.Exists(InstallerPath + ".part"), "開始下載");
        _stop.Cancel();
        await work.WaitAsync(TimeSpan.FromSeconds(10));
        Assert.Equal(UpdateStatus.Downloading, Saved.Status);
        // 程式被結束時可能來不及刪。
        File.WriteAllText(InstallerPath + ".part", "");

        Restart();
        await _service.TickAsync();

        Assert.Equal(UpdateStatus.Available, Saved.Status);
        Assert.Equal([_files.State], Directory.GetFiles(_files.Folder));
        Assert.Empty(_errors);
    }

    [Fact]
    public async Task Version_installed_by_hand_is_not_installed_again()
    {
        await FirstTick();

        Restart("1.1.0");
        await _service.TickAsync();

        Assert.Equal((UpdateStatus.UpToDate, null), (Saved.Status, Saved.Manifest));
        Assert.Equal([_files.State], Directory.GetFiles(_files.Folder));
    }
}
