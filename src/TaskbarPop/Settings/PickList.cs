using System.ComponentModel;
using TaskbarPop.Core;

namespace TaskbarPop.Settings;

/// <summary>加入 App 面板裡的一列。</summary>
internal sealed class PickRow(PickList list, PopItem app, AppIcon icon, bool isAdded) : INotifyPropertyChanged
{
    private bool _isChecked;

    public event PropertyChangedEventHandler? PropertyChanged;

    public PopItem App => app;

    public string Name => app.Name;

    public AppIcon Icon => icon;

    /// <summary>已經在群組裡，不能改。</summary>
    public bool IsAdded { get; } = isAdded;

    public string Status => IsAdded ? Texts.Current.Added : "";

    public bool CanChange => !IsAdded && (_isChecked || list.HasRoom);

    public bool IsChecked
    {
        get => IsAdded || _isChecked;
        set
        {
            if (value == IsChecked || !CanChange)
                return;
            _isChecked = value;
            list.Choose(this, value);
        }
    }

    public void Refresh() => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(null));
}

/// <summary>加入 App 面板的內容：搜尋、勾選與還可以加幾個。</summary>
internal sealed class PickList
{
    private readonly int _room;
    private readonly List<PickRow> _chosen = [];
    private readonly List<PickRow> _rows;

    public PickList(IReadOnlyList<PopItem> apps, PopGroup group, AppIcons icons)
    {
        _room = GroupConfigLoader.MaxItems - group.Items.Count;
        var added = group.Items.Where(i => i.AppId is not null).Select(i => i.AppId!).ToHashSet(StringComparer.OrdinalIgnoreCase);
        _rows = [.. apps.Select(app => new PickRow(this, app, icons.For(app), added.Contains(app.AppId!)))];
    }

    public event Action? Changed;

    public bool HasRoom => _chosen.Count < _room;

    public bool CanAdd => _chosen.Count > 0;

    /// <summary>照勾選的順序。</summary>
    public IReadOnlyList<PopItem> Chosen => [.. _chosen.Select(r => r.App)];

    public string Note => HasRoom ? Texts.Current.RoomForMore(_room - _chosen.Count) : Texts.Current.LimitReached(GroupConfigLoader.MaxItems);

    public string AddText => CanAdd ? Texts.Current.AddCount(_chosen.Count) : Texts.Current.Add;

    /// <summary>名稱的任何部分符合就列出，不分大小寫。</summary>
    public IReadOnlyList<PickRow> Search(string text)
    {
        var wanted = text.Trim();
        return [.. _rows.Where(r => r.Name.Contains(wanted, StringComparison.OrdinalIgnoreCase))];
    }

    /// <summary>換語言時呼叫，勾選不變。</summary>
    public void Refresh()
    {
        _rows.ForEach(r => r.Refresh());
        Changed?.Invoke();
    }

    internal void Choose(PickRow row, bool chosen)
    {
        var hadRoom = HasRoom;
        if (chosen)
            _chosen.Add(row);
        else
            _chosen.Remove(row);
        // 剛好放滿或剛好空出位置時，其他列能不能勾選才會改變。
        if (HasRoom != hadRoom)
            _rows.ForEach(r => r.Refresh());
        Changed?.Invoke();
    }
}
