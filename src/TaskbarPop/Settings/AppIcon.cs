using System.ComponentModel;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using TaskbarPop.Core;
using TaskbarPop.Shell;

namespace TaskbarPop.Settings;

/// <summary>畫面第一次用到時才在背景載入的圖示；載入前是空的。</summary>
/// <param name="load">不是載入 App 的圖示時才給；回 null 就一直是空的。</param>
internal sealed class AppIcon(PopItem item, StaThread shell, Func<int, BitmapSource?>? load = null) : INotifyPropertyChanged
{
    // 畫面上最大 24，這個大小在 200% 縮放時仍然清楚。
    private const int Size = 48;

    private ImageSource? _image;
    private bool _asked;
    private bool _canRunAsAdmin;
    private bool _askedAdmin;

    public event PropertyChangedEventHandler? PropertyChanged;

    public ImageSource? Image
    {
        get
        {
            if (!_asked)
            {
                _asked = true;
                Load();
            }
            return _image;
        }
    }

    /// <summary>圖示幾乎都是白色或很淺的顏色；載入前是 false。</summary>
    public bool IsPale { get; private set; }

    /// <summary>可以用系統管理員身分啟動；查到之前是 false。</summary>
    public bool CanRunAsAdmin
    {
        get
        {
            if (!_askedAdmin)
            {
                _askedAdmin = true;
                FindAdmin();
            }
            return _canRunAsAdmin;
        }
    }

    private async void FindAdmin()
    {
        _canRunAsAdmin = await shell.Run(() => OpenWindows.CanRunAsAdmin(item));
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(CanRunAsAdmin)));
    }

    private async void Load()
    {
        (_image, IsPale) = await shell.Run(() =>
        {
            var image = load is null ? ShellIcon.Load(item, Size) : load(Size);
            return (image, image is not null && IconTone.IsPale(image));
        });
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(null));
    }
}

/// <summary>同一個 App 只載入一次，換頁或重畫清單時圖示才不會閃。</summary>
internal sealed class AppIcons(StaThread shell)
{
    private readonly Dictionary<string, AppIcon> _known = new(StringComparer.OrdinalIgnoreCase);

    public AppIcon For(PopItem item)
    {
        var key = $"{item.AppId ?? $"path:{item.Path}"}\n{item.Icon}";
        if (!_known.TryGetValue(key, out var icon))
            _known[key] = icon = new AppIcon(item, shell);
        return icon;
    }

    /// <summary>群組的自訂圖示；沒有自訂或圖片不能用時一直是空的，要改顯示前四個 App。</summary>
    public AppIcon ForGroup(PopGroup group)
    {
        var key = $"group\n{group.Icon}";
        if (!_known.TryGetValue(key, out var icon))
            _known[key] = icon = new AppIcon(new PopItem("", null, null), shell, size => CustomIcons.Load(group.Icon, size));
        return icon;
    }
}
