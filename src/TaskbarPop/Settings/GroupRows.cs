using System.ComponentModel;
using TaskbarPop.Core;

namespace TaskbarPop.Settings;

/// <summary>左欄的一個群組。</summary>
internal sealed class GroupRow(PopGroup group, AppIcons icons) : INotifyPropertyChanged
{
    private string _name = group.Name;

    public event PropertyChangedEventHandler? PropertyChanged;

    public string Id => group.Id;

    public string Name
    {
        get => _name;
        set
        {
            _name = value;
            PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(Name)));
        }
    }

    public string Count => group.Items.Count == 0 ? Texts.Current.NoApps : Texts.Current.AppCount(group.Items.Count);

    /// <summary>前四個 App，和工作列上的群組圖示相同。</summary>
    public IReadOnlyList<AppIcon> Icons { get; private set; } = [.. group.Items.Take(4).Select(icons.For)];

    /// <summary>自訂的圖示；它是空的時候顯示前四個 App。</summary>
    public AppIcon OwnIcon { get; private set; } = icons.ForGroup(group);

    /// <summary>圖示換了。</summary>
    public void ShowIcons(PopGroup now)
    {
        (Icons, OwnIcon) = ([.. now.Items.Take(4).Select(icons.For)], icons.ForGroup(now));
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(Icons)));
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(OwnIcon)));
    }

    /// <summary>換語言時呼叫。</summary>
    public void Refresh() => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(Count)));
}

/// <summary>右欄的一個 App。</summary>
internal sealed class ItemRow(int index, PopItem item, AppIcon icon) : INotifyPropertyChanged
{
    private string _name = item.Name;
    private bool _isAdmin = item.IsAdmin;
    private AppIcon _icon = icon;

    public event PropertyChangedEventHandler? PropertyChanged;

    public int Index => index;

    public AppIcon Icon
    {
        get => _icon;
        set
        {
            _icon = value;
            Refresh();
        }
    }

    public string Name
    {
        get => _name;
        set
        {
            _name = value;
            Refresh();
        }
    }

    /// <summary>永遠以系統管理員身分啟動。</summary>
    public bool IsAdmin
    {
        get => _isAdmin;
        set
        {
            _isAdmin = value;
            Refresh();
        }
    }

    public string IconLabel => Texts.Current.ChangeIconOf(Name);

    public string AdminLabel => Texts.Current.AlwaysRunAppAsAdmin(Name);

    public string MoveLabel => Texts.Current.Reorder(Name);

    public string RemoveLabel => Texts.Current.Remove(Name);

    /// <summary>名稱或語言變了。</summary>
    public void Refresh() => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(null));
}
