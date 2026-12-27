using System.ComponentModel;
using TaskbarPop.Core;

namespace TaskbarPop.Settings;

/// <summary>設定視窗的 DataContext：畫面上固定的文字都繫結到 Now，換語言時一起更新。</summary>
internal sealed class LiveTexts : INotifyPropertyChanged
{
    public event PropertyChangedEventHandler? PropertyChanged;

    public Texts Now { get; private set; } = Texts.Current;

    /// <summary>換成 Texts.Current 的語言並通知，回傳有沒有換。</summary>
    // 不能只看設定有沒有變：顯示錯誤訊息前也會重讀設定，Texts.Current 可能已經先換了。
    public bool Refresh()
    {
        if (Now == Texts.Current)
            return false;
        Now = Texts.Current;
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(Now)));
        return true;
    }
}

/// <summary>settings.json 目前的內容；別處改了檔案也會跟上。</summary>
internal sealed class LookSettings : IDisposable
{
    private readonly FileWatch _watch;
    private PopSettings? _loaded;
    private bool _disposed;

    /// <summary>這裡還不讀檔案，先用預設值。</summary>
    public LookSettings(string path)
    {
        Path = path;
        _watch = new FileWatch(path, Reload);
    }

    /// <summary>第一次讀到，或內容和之前不同。</summary>
    public event Action? Changed;

    public string Path { get; }

    public PopSettings Current => _loaded ?? new PopSettings(PopStyle.Circle, PopFeel.Soft);

    /// <summary>暫時讀不到時維持原本的內容，稍後再讀。</summary>
    public void Reload()
    {
        // 關閉之前檔案的變動可能已經排入通知了。
        if (_disposed)
            return;
        if (PopSettings.TryLoad(Path) is not { } now)
        {
            _watch.TryAgainLater();
            return;
        }
        if (now == _loaded)
            return;
        _loaded = now;
        Changed?.Invoke();
    }

    public void Dispose()
    {
        _disposed = true;
        _watch.Dispose();
    }
}
