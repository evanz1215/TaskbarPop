using System.Windows.Threading;

namespace TaskbarPop.Settings;

/// <summary>檔案有動靜時在建立它的 UI 執行緒上通知，包含自己寫的；內容有沒有變由收到的人判斷。</summary>
internal sealed class FileWatch : IDisposable
{
    // 編輯器存一次檔會有好幾個通知，中間可能短暫沒有檔案或只寫到一半。
    private static readonly TimeSpan Settle = TimeSpan.FromMilliseconds(200);
    private static readonly TimeSpan Retry = TimeSpan.FromSeconds(1);

    private readonly FileSystemWatcher _watcher;
    private readonly DispatcherTimer _timer = new();

    public FileWatch(string path, Action changed)
    {
        var folder = Path.GetDirectoryName(Path.GetFullPath(path))!;
        // 資料夾不存在就沒有東西可以看。
        Directory.CreateDirectory(folder);
        _timer.Tick += (_, _) =>
        {
            _timer.Stop();
            changed();
        };
        _watcher = new FileSystemWatcher(folder, Path.GetFileName(path));
        _watcher.Changed += (_, _) => Notify();
        _watcher.Created += (_, _) => Notify();
        _watcher.Deleted += (_, _) => Notify();
        _watcher.Renamed += (_, _) => Notify();
        // 通知太多而漏掉時也要重看一次。
        _watcher.Error += (_, _) => Notify();
        _watcher.EnableRaisingEvents = true;
    }

    /// <summary>檔案暫時讀不到，等一下再通知一次。</summary>
    public void TryAgainLater() => Start(Retry);

    public void Dispose()
    {
        _watcher.Dispose();
        _timer.Stop();
    }

    private void Notify() => _timer.Dispatcher.BeginInvoke(() => Start(Settle));

    private void Start(TimeSpan delay)
    {
        _timer.Stop();
        _timer.Interval = delay;
        _timer.Start();
    }
}
