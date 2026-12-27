using System.ComponentModel;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using TaskbarPop.Core;

namespace TaskbarPop.Settings;

/// <summary>加入 App 的面板，蓋在設定視窗上。</summary>
internal sealed partial class AppPicker : UserControl
{
    private readonly PopGroup _group;
    private PickList? _list;

    public AppPicker(PopGroup group, LiveTexts texts)
    {
        DataContext = texts;
        InitializeComponent();
        _group = group;
        Loaded += (_, _) => SearchBox.Focus();
        // 面板關閉後就不用再更新，但是 texts 會一直留著。
        PropertyChangedEventManager.AddHandler(texts, OnTextsChanged, "");
        ShowTexts();
    }

    /// <summary>照勾選的順序；取消時是空的。</summary>
    public event Action<IReadOnlyList<PopItem>>? Closed;

    public string GroupId => _group.Id;

    /// <summary>已安裝的 App 讀好了。</summary>
    public void Show(PickList list)
    {
        _list = list;
        list.Changed += () => ShowState(list);
        ShowState(list);
        Search();
    }

    protected override void OnPreviewKeyDown(KeyEventArgs e)
    {
        base.OnPreviewKeyDown(e);
        if (e.Key != Key.Escape)
            return;
        e.Handled = true;
        Closed?.Invoke([]);
    }

    private void OnSearch(object sender, TextChangedEventArgs e)
    {
        SearchHint.Visibility = SearchBox.Text.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
        Search();
    }

    private void Search()
    {
        if (_list is null)
            return;
        var rows = _list.Search(SearchBox.Text);
        AppList.ItemsSource = rows;
        (AppList.Template.FindName("Scroll", AppList) as ScrollViewer)?.ScrollToTop();
        NothingFound.Visibility = rows.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private void OnTextsChanged(object? sender, PropertyChangedEventArgs e) => ShowTexts();

    private void ShowTexts()
    {
        Heading.Text = Texts.Current.AddAppsTo(_group.Name);
        if (_list is not null)
            _list.Refresh();
        // 清單讀進來之前先顯示還可以加幾個。
        else
            ShowState(new PickList([], _group, new AppIcons(null!)));
    }

    private void ShowState(PickList list)
    {
        Note.Text = list.Note;
        Add.Content = list.AddText;
        Add.IsEnabled = list.CanAdd;
    }

    private void OnAdd(object sender, RoutedEventArgs e) => Closed?.Invoke(_list!.Chosen);

    private void OnCancel(object sender, RoutedEventArgs e) => Closed?.Invoke([]);

    private void OnOutsidePressed(object sender, MouseButtonEventArgs e) => Closed?.Invoke([]);
}
