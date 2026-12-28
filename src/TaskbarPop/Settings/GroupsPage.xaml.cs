using System.Collections.ObjectModel;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Threading;
using TaskbarPop.Core;
using TaskbarPop.Shell;
using TaskbarPop.UI;

namespace TaskbarPop.Settings;

/// <summary>群組頁：左邊選群組，右邊改名稱與 App。資料與存檔都在 GroupsSession。</summary>
internal sealed partial class GroupsPage : UserControl
{
    private const double RowHeight = 42;
    private const double ScrollEdge = 24;

    private readonly GroupsSession _session;
    private readonly SettingsFiles _files;
    private readonly AppIcons _icons;
    private readonly ObservableCollection<GroupRow> _groups = [];
    private readonly ObservableCollection<ItemRow> _items = [];
    private readonly DispatcherTimer _dragScroll = new() { Interval = TimeSpan.FromMilliseconds(40) };
    private IReadOnlyList<PopGroup>? _shownGroups;
    private string? _shownGroup;
    private bool _redrawing;
    private bool _showingPin;
    private Drag? _drag;

    public GroupsPage(GroupsSession session, SettingsFiles files, AppIcons icons, LiveTexts texts)
    {
        DataContext = texts;
        InitializeComponent();
        (_session, _files, _icons) = (session, files, icons);
        GroupList.ItemsSource = _groups;
        ItemList.ItemsSource = _items;
        _dragScroll.Tick += (_, _) => ScrollWhileDragging();
        session.Changed += Redraw;
        session.PinChanged += ShowPin;
        texts.PropertyChanged += (_, _) => ShowTexts();
        Redraw();
    }

    /// <summary>按了「加入 App」。</summary>
    public event Action? PickRequested;

    public event Action<Notice>? Noticed;

    /// <summary>讓使用者選檔案，取消時是空的；測試時換掉。</summary>
    public Func<Window?, IReadOnlyList<string>> ChooseFiles { get; init; } = AskForFiles;

    /// <summary>讓使用者選圖片，取消時是 null；測試時換掉。</summary>
    public Func<Window?, string?> ChooseImage { get; init; } = AskForImage;

    /// <summary>正在選檔案，這時視窗不能操作。</summary>
    public bool IsBrowsing { get; private set; }

    /// <summary>加入 App 的面板關閉後，焦點回到打開它的按鈕；按鈕已經停用時回到清單。</summary>
    public void FocusAfterPicking()
    {
        if (!AddApp.Focus())
            GroupList.Focus();
    }

    private void Redraw()
    {
        // 換掉各列之後，拖曳中的那一列就不在了。
        CancelDrag();
        var problem = _session.Errors.Count > 0;
        Problem.Visibility = Visible(problem);
        Editor.Visibility = Visible(!problem);
        ProblemList.Children.Clear();
        foreach (var error in _session.Errors)
            ProblemList.Children.Add(new TextBlock { Text = error, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 0, 0, 4) });

        _redrawing = true;
        // 只換選擇時不必重做左欄，焦點也才會留著。
        if (!ReferenceEquals(_shownGroups, _session.Groups))
            Replace(_groups, _session.Groups.Select(g => new GroupRow(g, _icons)));
        _shownGroups = _session.Groups;
        GroupList.SelectedIndex = _groups.ToList().FindIndex(g => g.Id == _session.SelectedId);
        _redrawing = false;
        GroupIconButton.Content = GroupList.SelectedItem;

        var group = _session.Selected;
        NoGroups.Visibility = Visible(group is null);
        GroupPanel.Visibility = Visible(group is not null);
        var items = group?.Items ?? [];
        Replace(_items, items.Select((item, i) => new ItemRow(i, item, _icons.For(item))));
        NoItems.Visibility = Visible(items.Count == 0);
        var full = items.Count >= GroupConfigLoader.MaxItems;
        AddApp.IsEnabled = Browse.IsEnabled = !full;
        ShowCount();
        // 名稱沒變就不碰，正在輸入時游標才不會跳走。
        if (group is not null && (_shownGroup != group.Id || GroupName.EditedName != group.Name))
            GroupName.Show(group.Name);
        _shownGroup = group?.Id;
        ShowPin();
    }

    /// <summary>換語言時只更新文字，不重做各列：焦點與正在輸入的名稱都要留著。</summary>
    private void ShowTexts()
    {
        foreach (var group in _groups)
            group.Refresh();
        foreach (var item in _items)
            item.Refresh();
        ShowCount();
        ShowPin();
    }

    private void ShowCount() => Count.Text = _items.Count >= GroupConfigLoader.MaxItems
        ? Texts.Current.GroupIsFull(GroupConfigLoader.MaxItems)
        : Texts.Current.CountOfMax(_items.Count, GroupConfigLoader.MaxItems);

    private static Visibility Visible(bool visible) => visible ? Visibility.Visible : Visibility.Collapsed;

    private static void Replace<T>(ObservableCollection<T> rows, IEnumerable<T> wanted)
    {
        rows.Clear();
        foreach (var row in wanted)
            rows.Add(row);
    }

    private void ShowPin()
    {
        var canRequest = _session.CanRequestPin;
        PinInfo.Visibility = Visible(!canRequest && _session.CanPin);
        PinText.Text = Texts.Current.ShortcutReady(_session.Selected?.Name ?? "");

        _showingPin = true;
        PinRow.Visibility = Visible(canRequest);
        PinBox.IsChecked = _session.IsPinning || _session.Pin == PinState.Pinned;
        PinBox.IsEnabled = _session.CanChangePin;
        PinBox.ToolTip = _session.Selected is { Items.Count: 0 } ? Texts.Current.AddAnAppFirst : null;
        PinWaiting.Visibility = Visible(_session.IsPinning && !_session.PinsDirectly);
        _showingPin = false;
    }

    // 用 Checked 與 Unchecked：輔助工具切換時不會有 Click。
    private void OnPinSwitched(object sender, RoutedEventArgs e)
    {
        if (_showingPin)
            return;
        if (PinBox.IsChecked == true)
            _session.RequestPin();
        else
            _session.Unpin();
        // 勾選只反映工作列的實際情況，沒有改成時要回到原本的樣子。
        ShowPin();
    }

    private void OnGroupSelected(object sender, SelectionChangedEventArgs e)
    {
        if (!_redrawing && GroupList.SelectedItem is GroupRow row && row.Id != _session.SelectedId)
        {
            var hadFocus = GroupList.IsKeyboardFocusWithin;
            _session.Select(row.Id);
            // 重畫時換掉了各列，要接著用上下鍵選就得把焦點放回來。
            if (hadFocus)
                FocusSelectedGroup();
        }
    }

    private void FocusSelectedGroup()
    {
        GroupList.UpdateLayout();
        (GroupList.ItemContainerGenerator.ContainerFromIndex(GroupList.SelectedIndex) as ListBoxItem)?.Focus();
    }

    private void OnAddGroup(object sender, RoutedEventArgs e)
    {
        _session.AddGroup();
        UpdateLayout();
        GroupName.Focus();
        GroupName.SelectAll();
    }

    private void OnRemoveGroup(object sender, RoutedEventArgs e) => _session.RemoveGroup();

    private void OnGroupNameEdited(object? sender, EventArgs e)
    {
        _session.RenameGroup(GroupName.EditedName);
        if (GroupList.SelectedItem is GroupRow row && _session.Selected is { } group)
            row.Name = group.Name;
        ShowPin();
        RevertUnsavedName();
    }

    /// <summary>
    /// 太長的名稱沒有存。還在輸入時不動它；離開欄位時也會走到這裡，這時還原成目前存的名稱。
    /// 輔助工具直接填值時欄位可能沒有焦點，就馬上還原。
    /// </summary>
    private void RevertUnsavedName()
    {
        if (GroupName.IsKeyboardFocused || _session.Selected is not { } group || GroupName.EditedName == group.Name)
            return;
        GroupName.Show(group.Name);
        Report(Texts.Current.NameTooLong(GroupDocument.MaxGroupNameLength));
    }

    private void OnGroupRenamed(object? sender, EventArgs e) => _session.GroupRenamed();

    // 換掉各列時，舊的名稱欄才失去焦點；那時它的位置已經是別的 App。
    private void OnItemNameEdited(object? sender, EventArgs e)
    {
        if (sender is not NameBox { DataContext: ItemRow row } box || !_items.Contains(row))
            return;
        _session.RenameItem(row.Index, box.EditedName);
        row.Name = box.EditedName;
    }

    // 用 Checked 而不是 Click：輔助工具切換時不會觸發 Click。畫出或換掉各列時也會觸發，那時和原本的相同，或那一列已經不在了。
    private void OnAdminChanged(object sender, RoutedEventArgs e)
    {
        if (sender is not ToggleButton { DataContext: ItemRow row } shield || !_items.Contains(row))
            return;
        var isAdmin = shield.IsChecked == true;
        if (isAdmin == row.IsAdmin)
            return;
        if (_session.SetAdmin(row.Index, isAdmin))
            row.IsAdmin = isAdmin;
        else
            row.Refresh();
    }

    private void OnRemoveItem(object sender, RoutedEventArgs e)
    {
        var index = RowOf(sender).Index;
        _session.RemoveItem(index);
        if (_items.Count > 0)
            FocusInRow(Math.Min(index, _items.Count - 1), "Remove");
        else
            AddApp.Focus();
    }

    private void OnAddApp(object sender, RoutedEventArgs e) => PickRequested?.Invoke();

    private void OnBrowse(object sender, RoutedEventArgs e)
    {
        // 對話框開著時，選到的群組可能因為別處改了檔案或再開一次設定視窗而改變。
        if (_session.Selected is not { } group)
            return;
        IsBrowsing = true;
        try
        {
            var paths = ChooseFiles(Window.GetWindow(this));
            if (paths.Count > 0)
                _session.AddFiles(group, paths);
        }
        finally
        {
            IsBrowsing = false;
        }
    }

    private static IReadOnlyList<string> AskForFiles(Window? owner)
    {
        // 選到捷徑時要加入捷徑本身，和拖進來一樣。
        var dialog = new Microsoft.Win32.OpenFileDialog { Multiselect = true, DereferenceLinks = false };
        return dialog.ShowDialog(owner) == true ? dialog.FileNames : [];
    }

    private static string? AskForImage(Window? owner)
    {
        // 選到捷徑時用捷徑自己的圖示，和加進群組的捷徑一樣。
        var dialog = new Microsoft.Win32.OpenFileDialog
        {
            DereferenceLinks = false,
            Filter = $"{Texts.Current.ImagesAndPrograms}|{CustomIcons.Patterns}",
        };
        return dialog.ShowDialog(owner) == true ? dialog.FileName : null;
    }

    private void OnGroupIcon(object sender, RoutedEventArgs e)
    {
        if (_session.Selected is { } group)
            OpenMenu(IconMenu(group, null, 0), GroupIconButton);
    }

    private void OnItemIcon(object sender, RoutedEventArgs e)
    {
        var index = RowOf(sender).Index;
        if (_session.Selected is { } group && index < group.Items.Count)
            OpenMenu(IconMenu(group, group.Items[index], index), (UIElement)sender);
    }

    private static void OpenMenu(ContextMenu menu, UIElement button)
    {
        menu.PlacementTarget = button;
        menu.Placement = PlacementMode.Bottom;
        menu.IsOpen = true;
    }

    /// <summary>選擇圖片與恢復原本的圖示。</summary>
    /// <param name="item">null 是群組的圖示。</param>
    internal ContextMenu IconMenu(PopGroup group, PopItem? item, int index)
    {
        var choose = new MenuItem { Header = Texts.Current.ChooseImage };
        choose.Click += (_, _) => ChangeIcon(group, item, index);
        var restore = new MenuItem { Header = Texts.Current.RestoreIcon, IsEnabled = (item is null ? group.Icon : item.Icon) is not null };
        restore.Click += (_, _) =>
        {
            _session.RestoreIcon(group, item, index);
            FocusIcon(item, index);
        };
        var menu = new ContextMenu { Items = { choose, restore }, FontFamily = FontFamily, FontSize = FontSize };
        // 選單不在視窗的樹裡，視窗的深淺色樣式要另外給它。
        foreach (var styles in Window.GetWindow(this)?.Resources.MergedDictionaries ?? [])
            menu.Resources.MergedDictionaries.Add(styles);
        return menu;
    }

    // async void：意料外的例外會交給 DispatcherUnhandledException 記錄並顯示。
    private async void ChangeIcon(PopGroup group, PopItem? item, int index)
    {
        string? file;
        IsBrowsing = true;
        try
        {
            file = ChooseImage(Window.GetWindow(this));
        }
        finally
        {
            IsBrowsing = false;
        }
        if (file is null)
            return;
        // 複製圖片時使用者可能已經去做別的事，焦點還在原地才放回來。
        var focused = Keyboard.FocusedElement;
        await _session.ChangeIconAsync(group, item, index, file);
        if (ReferenceEquals(focused, Keyboard.FocusedElement) || Keyboard.FocusedElement is null or Window)
            FocusIcon(item, index);
    }

    /// <summary>重畫時換掉了各列，焦點要放回同一個位置的圖示。</summary>
    private void FocusIcon(PopItem? item, int index)
    {
        if (item is null)
            GroupIconButton.Focus();
        else if (index < _items.Count)
            FocusInRow(index, "ChangeIcon");
    }

    private void OnOpenShortcuts(object sender, RoutedEventArgs e) => Report(OpenTarget.ShortcutsFolder(_files));

    private void OnOpenGroupsFile(object sender, RoutedEventArgs e) => Report(OpenTarget.GroupsFile(_files));

    private void Report(string? problem)
    {
        if (problem is not null)
            Noticed?.Invoke(new Notice(problem));
    }

    private static ItemRow RowOf(object control) => (ItemRow)((FrameworkElement)control).DataContext;

    private void FocusInRow(int index, string part)
    {
        ItemList.UpdateLayout();
        if (ItemList.ItemContainerGenerator.ContainerFromIndex(index) is not ContentPresenter row)
            return;
        row.BringIntoView();
        ((UIElement)ItemList.ItemTemplate.FindName(part, row)).Focus();
    }

    /* ---------- 從別的地方拖檔案進來 ---------- */

    private void OnDragOver(object sender, DragEventArgs e)
    {
        var files = e.Data.GetDataPresent(DataFormats.FileDrop);
        DropHint.Visibility = Visible(files);
        e.Effects = files ? DragDropEffects.Copy | DragDropEffects.Link : DragDropEffects.None;
        // 名稱欄自己也會處理拖放，不能讓它拒絕檔案。
        e.Handled = true;
    }

    private void OnDragLeave(object sender, DragEventArgs e)
    {
        // 在裡面的控制項之間移動時也會收到。
        var at = e.GetPosition(GroupPanel);
        if (at.X <= 0 || at.Y <= 0 || at.X >= GroupPanel.ActualWidth || at.Y >= GroupPanel.ActualHeight)
            DropHint.Visibility = Visibility.Collapsed;
    }

    private void OnDrop(object sender, DragEventArgs e)
    {
        DropHint.Visibility = Visibility.Collapsed;
        e.Handled = true;
        if (e.Data.GetData(DataFormats.FileDrop) is string[] { Length: > 0 } paths)
            _session.AddFiles(paths);
    }

    /* ---------- 調整順序 ---------- */

    private sealed record Drag(UIElement Grip, int From, double StartY)
    {
        /// <summary>移動夠遠才算拖曳，只是點一下不會動到順序。</summary>
        public bool Moving { get; set; }

        public int Gap { get; set; }
    }

    private void OnGripKeyDown(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Escape && _drag is not null)
        {
            e.Handled = true;
            CancelDrag();
            return;
        }
        if (e.Key is not (Key.Up or Key.Down))
            return;
        // 到了頭尾也要攔下來，焦點才不會跑到別的控制項。
        e.Handled = true;
        if (_drag is not null)
            return;
        var from = RowOf(sender).Index;
        Move(from, e.Key == Key.Up ? from - 1 : from + 1);
    }

    private void Move(int from, int to)
    {
        if (_session.MoveItem(from, to))
            FocusInRow(to, "Grip");
    }

    private void OnGripPressed(object sender, MouseButtonEventArgs e)
    {
        // 按鈕自己也會抓住滑鼠，不能讓它處理。
        e.Handled = true;
        var grip = (UIElement)sender;
        grip.Focus();
        if (!grip.CaptureMouse())
            return;
        var from = RowOf(sender).Index;
        _drag = new Drag(grip, from, e.GetPosition(ItemList).Y) { Gap = from };
    }

    private void OnGripMoved(object sender, MouseEventArgs e)
    {
        if (_drag is not { } drag)
            return;
        var y = e.GetPosition(ItemList).Y;
        if (!drag.Moving)
        {
            if (Math.Abs(y - drag.StartY) < SystemParameters.MinimumVerticalDragDistance)
                return;
            drag.Moving = true;
            SetRowOpacity(drag.From, 0.4);
            _dragScroll.Start();
        }
        ShowDropMark(drag, y);
    }

    private void ShowDropMark(Drag drag, double y)
    {
        drag.Gap = RowDrag.GapAt(y, RowHeight, _items.Count);
        DropMark.Margin = new Thickness(0, Math.Max(0, drag.Gap * RowHeight - 1), 0, 0);
        DropMark.Visibility = Visibility.Visible;
    }

    private void ScrollWhileDragging()
    {
        if (_drag is not { } drag)
            return;
        var y = Mouse.GetPosition(ItemScroll).Y;
        if (y < ScrollEdge)
            ItemScroll.LineUp();
        else if (y > ItemScroll.ActualHeight - ScrollEdge)
            ItemScroll.LineDown();
        else
            return;
        ItemScroll.UpdateLayout();
        ShowDropMark(drag, Mouse.GetPosition(ItemList).Y);
    }

    private void OnGripReleased(object sender, MouseButtonEventArgs e)
    {
        if (_drag is not { } drag)
            return;
        e.Handled = true;
        CancelDrag();
        if (drag.Moving)
            Move(drag.From, RowDrag.Target(drag.From, drag.Gap));
    }

    // 拖曳中切換到別的視窗。
    private void OnGripLost(object sender, MouseEventArgs e) => CancelDrag();

    private void CancelDrag()
    {
        if (_drag is not { } drag)
            return;
        _drag = null;
        _dragScroll.Stop();
        DropMark.Visibility = Visibility.Collapsed;
        SetRowOpacity(drag.From, 1);
        drag.Grip.ReleaseMouseCapture();
    }

    private void SetRowOpacity(int index, double opacity)
    {
        if (ItemList.ItemContainerGenerator.ContainerFromIndex(index) is UIElement row)
            row.Opacity = opacity;
    }
}
