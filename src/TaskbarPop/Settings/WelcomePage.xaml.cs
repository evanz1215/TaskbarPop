using System.ComponentModel;
using System.Security;
using System.Windows;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Data;
using System.Windows.Input;
using TaskbarPop.Core;
using TaskbarPop.Host;

namespace TaskbarPop.Settings;

/// <summary>第 1 步的一個 App。</summary>
internal sealed class WelcomeApp(PopItem app, AppIcon icon, bool isChecked, Action changed) : INotifyPropertyChanged
{
    private bool _isChecked = isChecked;

    public event PropertyChangedEventHandler? PropertyChanged;

    public PopItem App => app;

    public string Name => app.Name;

    public AppIcon Icon => icon;

    public bool IsChecked
    {
        get => _isChecked;
        set
        {
            Check(value);
            changed();
        }
    }

    /// <summary>由類別一次改全部時用，不另外通知類別。</summary>
    public void Check(bool value)
    {
        _isChecked = value;
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(IsChecked)));
    }
}

/// <summary>第 1 步的一個類別。有勾選任何一個 App 就是有勾選，所以不會有空的群組。</summary>
internal sealed class WelcomeCategory : INotifyPropertyChanged
{
    private readonly string _id;
    private readonly Action _changed;

    /// <param name="changed">勾選變了。</param>
    public WelcomeCategory(Suggestion suggestion, AppIcons icons, Action changed)
    {
        (_id, Name, _changed) = (suggestion.Group.Id, suggestion.Group.Name, changed);
        Apps = [.. suggestion.Group.Items.Select(app => new WelcomeApp(app, icons.For(app), suggestion.IsChosen, Refresh))];
    }

    public event PropertyChangedEventHandler? PropertyChanged;

    public string Name { get; private set; }

    public IReadOnlyList<WelcomeApp> Apps { get; }

    public bool IsChecked
    {
        get => Apps.Any(app => app.IsChecked);
        set
        {
            foreach (var app in Apps)
                app.Check(value);
            Refresh();
        }
    }

    /// <summary>只有勾選的 App。</summary>
    public PopGroup Group => new(_id, Name, [.. Apps.Where(app => app.IsChecked).Select(app => app.App)]);

    /// <summary>換語言時呼叫，勾選不變。</summary>
    public void Rename(string name)
    {
        Name = name;
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(Name)));
    }

    private void Refresh()
    {
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(IsChecked)));
        _changed();
    }
}

internal enum PinStage { Checking, NotPinned, Waiting, Pinned }

/// <summary>第 2 步的一個群組。</summary>
internal sealed class WelcomeGroup(PopGroup group, AppIcons icons) : INotifyPropertyChanged
{
    public event PropertyChangedEventHandler? PropertyChanged;

    public PopGroup Group => group;

    public string Name => group.Name;

    /// <summary>前四個 App，和工作列上的群組圖示相同。</summary>
    public IReadOnlyList<AppIcon> Icons { get; } = [.. group.Items.Take(4).Select(icons.For)];

    public PinStage Stage { get; private set; } = PinStage.Checking;

    public bool IsPinned => Stage == PinStage.Pinned;

    /// <summary>現在能不能按「放到工作列」。</summary>
    public bool CanPut { get; private set; }

    public string Status => Stage switch
    {
        PinStage.Checking => Texts.Current.CheckingTaskbar,
        PinStage.Waiting => Texts.Current.WaitingForWindows,
        PinStage.Pinned => Texts.Current.OnTaskbar,
        _ => "",
    };

    /// <param name="busy">有任何一組在等 Windows 確認，同時只能有一個請求。</param>
    public void Show(PinStage stage, bool busy)
    {
        var changed = stage != Stage;
        (Stage, CanPut) = (stage, stage == PinStage.NotPinned && !busy);
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(CanPut)));
        // 狀態沒變就不通知，輔助工具才不會再讀一次。
        if (changed)
            Refresh();
    }

    /// <summary>狀態或語言變了。</summary>
    public void Refresh() => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(null));
}

/// <summary>第一次打開時的三個步驟：選 App、放到工作列、開機自動啟動。蓋在設定視窗上。</summary>
internal sealed partial class WelcomePage : UserControl
{
    private const int Steps = 3;

    private readonly GroupsSession _session;
    private readonly SettingsFiles _files;
    private readonly AutoStart _autoStart;
    private readonly AppIcons _icons;
    private readonly Action _startBackground;
    private readonly Func<bool> _isForeground;
    private IReadOnlyList<PopItem>? _installed;
    private IReadOnlyList<WelcomeCategory> _categories = [];
    private IReadOnlyList<WelcomeGroup> _groups = [];
    private bool _waiting;
    private int _step;
    // 焦點還沒放到這一步開始的位置；視窗不在前景時先留著，回到前景才放。
    private bool _focusDue;

    /// <param name="startBackground">啟動背景程式；groups.json 建立好之後呼叫一次。</param>
    /// <param name="isForeground">視窗是不是在前景；不在時不移動焦點。</param>
    public WelcomePage(
        GroupsSession session, SettingsFiles files, AutoStart autoStart, AppIcons icons, LiveTexts texts, Action startBackground,
        Func<bool> isForeground)
    {
        DataContext = texts;
        InitializeComponent();
        (_session, _files, _autoStart, _icons, _startBackground) = (session, files, autoStart, icons, startBackground);
        _isForeground = isForeground;
        // 用別的資料夾執行時不能改，開關就不能顯示成打開。
        AutoStartSwitch.IsEnabled = AutoStart.CanChange;
        AutoStartSwitch.IsChecked = AutoStart.CanChange;
        // 歡迎畫面關閉後就不用再更新，但是 texts 會一直留著。
        PropertyChangedEventManager.AddHandler(texts, OnTextsChanged, "");
        GoTo(1);
    }

    /// <summary>三步都做完，或是改成直接到群組頁。</summary>
    public event Action? Finished;

    /// <summary>結束之後才要顯示的提示。</summary>
    public event Action<Notice>? Noticed;

    /// <summary>已安裝的 App 讀好了；讀不到時是空的。</summary>
    public void Show(IReadOnlyList<PopItem> installed)
    {
        _installed = installed;
        _categories = [.. Suggestions.For(installed, Texts.Current).Select(s => new WelcomeCategory(s, _icons, ShowTexts))];
        CategoryList.ItemsSource = _categories;
        ShowTexts();
        // 排版後才有勾選方塊可以放焦點。
        CategoryList.UpdateLayout();
        // 焦點還在標題，表示使用者沒有自己移走。
        _focusDue |= Heading.IsFocused;
        if (_isForeground())
            FocusIfDue();
    }

    /// <summary>在目前的步驟說明哪裡沒有成功，按下一個按鈕時才消失。</summary>
    /// <param name="offersFolder">旁邊加上打開捷徑資料夾的按鈕。</param>
    public void ShowProblem(string text, bool offersFolder = false)
    {
        Problem.Text = text;
        ProblemFolder.Visibility = Visible(offersFolder);
        if (text.Length > 0)
            Announce(Problem);
    }

    /// <summary>視窗到前景時呼叫：焦點放到這一步開始的位置，已經在操作時留在原處。</summary>
    public void TakeFocus()
    {
        var window = FocusManager.GetFocusScope(this);
        var current = FocusManager.GetFocusedElement(window) as UIElement;
        var isNew = _focusDue || current is not { IsVisible: true, IsEnabled: true } || !IsAncestorOf(current);
        var target = isNew ? FirstFocus() : current!;
        // 移動焦點時會再進來一次，所以要先改。
        _focusDue = false;
        FocusManager.SetFocusedElement(window, target);
        target.Focus();
        if (isNew)
            AnnounceStep();
    }

    /// <summary>視窗拿到焦點時呼叫；這一步已經放過焦點就不動。</summary>
    public void FocusIfDue()
    {
        if (_focusDue)
            TakeFocus();
    }

    // 換步驟後焦點就在主要按鈕，所以按著不放時自動重複的按鍵不能算，放開再按才算。
    protected override void OnPreviewKeyDown(KeyEventArgs e)
    {
        base.OnPreviewKeyDown(e);
        if (e is { IsRepeat: true, Key: Key.Enter or Key.Space })
            e.Handled = true;
    }

    /// <summary>這一步開始時焦點的位置：第一個類別或主要按鈕。清單還沒讀好時按鈕不能按，先放在標題。</summary>
    private UIElement FirstFocus()
    {
        if (_installed is null)
            return Heading;
        return _step == 1 && CategoryList.ItemContainerGenerator.ContainerFromIndex(0) is ContentPresenter first
            ? (UIElement)CategoryList.ItemTemplate.FindName("Category", first)
            : NextButton;
    }

    private void GoTo(int step)
    {
        _step = step;
        _focusDue = true;
        ShowProblem("");
        ChooseStep.Visibility = Visible(step == 1);
        TaskbarStep.Visibility = Visible(step == 2);
        AutoStartStep.Visibility = Visible(step == 3);
        GroupScroll.Visibility = Visible(_session.CanPutOnTaskbar);
        OpenFolder.Visibility = Visible(!_session.CanPutOnTaskbar);
        ShowTexts();
        if (_isForeground())
            FocusIfDue();
    }

    /// <summary>焦點不在標題，所以另外請輔助工具讀第幾步與標題。</summary>
    private void AnnounceStep()
    {
        Announce(StepText);
        Announce(Heading);
    }

    private static Visibility Visible(bool visible) => visible ? Visibility.Visible : Visibility.Collapsed;

    private static void Announce(UIElement text) =>
        UIElementAutomationPeer.CreatePeerForElement(text).RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);

    private void OnTextsChanged(object? sender, PropertyChangedEventArgs e)
    {
        // 同樣的 App 會得到同樣的類別與順序，只有名稱不同。
        if (_installed is not null)
        {
            foreach (var (category, suggestion) in _categories.Zip(Suggestions.For(_installed, Texts.Current)))
                category.Rename(suggestion.Group.Name);
        }
        foreach (var group in _groups)
            group.Refresh();
        ShowTexts();
    }

    private void ShowTexts()
    {
        var texts = Texts.Current;
        StepText.Text = texts.StepOf(_step, Steps);
        (Heading.Text, Hint.Text, NextButton.Content) = _step switch
        {
            1 => (texts.ChooseAppsTitle, texts.ChooseAppsHint,
                _installed is null || _categories.Any(c => c.IsChecked) ? texts.Next : texts.MakeOwnGroups),
            2 => (texts.PutOnTaskbarTitle, TaskbarHint(texts), texts.Next),
            _ => (texts.AutoStart, texts.AutoStartHint, texts.Finish),
        };
        NextButton.IsEnabled = _installed is not null;
        NoCategories.Text = _installed is null ? texts.LookingForApps : texts.NothingToSuggest;
        NoCategories.Visibility = Visible(_categories.Count == 0);
        // 第 1 步的說明在講下面的類別，沒有類別時就不顯示。
        Hint.Visibility = Visible(_step != 1 || _categories.Count > 0);
    }

    private string TaskbarHint(Texts texts) =>
        !_session.CanPutOnTaskbar ? texts.PinFromFolderHint
        : _session.PinsDirectly ? texts.PutOnTaskbarDirectlyHint
        : texts.PutOnTaskbarHint;

    private void OnNext(object sender, RoutedEventArgs e)
    {
        switch (_step)
        {
            case 1:
                CreateGroups();
                break;
            case 2:
                GoTo(3);
                break;
            default:
                SaveAutoStart();
                break;
        }
    }

    private void CreateGroups()
    {
        PopGroup[] chosen = [.. _categories.Where(c => c.IsChecked).Select(c => c.Group)];
        var result = _session.Create(chosen);
        if (result.Status == SaveStatus.Failed)
        {
            ShowProblem(Texts.Current.NotSaved(result.Reason!));
            return;
        }
        _startBackground();
        // 剛好在別處建立了檔案時，裡面的群組不是這裡選的。
        if (result.Status != SaveStatus.Saved || chosen.Length == 0)
        {
            Finished?.Invoke();
            return;
        }
        GoTo(2);
        if (!_session.CanPutOnTaskbar)
            return;
        GroupList.ItemsSource = _groups = [.. chosen.Select(g => new WelcomeGroup(g, _icons))];
        foreach (var group in _groups)
            CheckTaskbar(group);
    }

    private async void CheckTaskbar(WelcomeGroup group)
    {
        group.Show(PinStage.Checking, _waiting);
        var pinned = await _session.IsPinnedAsync(group.Group.Id);
        group.Show(pinned ? PinStage.Pinned : PinStage.NotPinned, _waiting);
    }

    // async void：意料外的例外會交給 DispatcherUnhandledException 記錄並顯示。
    private async void OnPut(object sender, RoutedEventArgs e)
    {
        var button = (Button)sender;
        if (button.DataContext is not WelcomeGroup { CanPut: true } group)
            return;
        // 按鈕接著會停用，焦點就不在這裡了。
        var hadFocus = button.IsKeyboardFocused;
        ShowProblem("");
        SetWaiting(group, PinStage.Waiting, waiting: true);
        var pinned = false;
        try
        {
            pinned = await _session.RequestPinAsync(
                group.Group, static () => Texts.Current.NotAnsweredYet, () => group.Show(PinStage.Pinned, _waiting));
        }
        finally
        {
            // 之前沒有等到的請求可能剛好在這時成功了。
            SetWaiting(group, pinned || group.IsPinned ? PinStage.Pinned : PinStage.NotPinned, waiting: false);
        }
        if (hadFocus && !IsKeyboardFocusWithin && !button.Focus())
            Heading.Focus();
    }

    /// <summary>其他組的按鈕在等待時也不能按，所以全部都要更新。</summary>
    private void SetWaiting(WelcomeGroup group, PinStage stage, bool waiting)
    {
        _waiting = waiting;
        group.Show(stage, waiting);
        foreach (var other in _groups.Where(g => g != group))
            other.Show(other.Stage, waiting);
    }

    // 「檢查中」不用讀，一開始每一組都是。
    private void OnStatusUpdated(object? sender, DataTransferEventArgs e)
    {
        if (e.TargetObject is TextBlock { DataContext: WelcomeGroup { Stage: PinStage.Waiting or PinStage.Pinned } } status)
            Announce(status);
    }

    private void OnOpenFolder(object sender, RoutedEventArgs e)
    {
        var problem = OpenTarget.ShortcutsFolder(_files);
        // 說明裡寫了打開之後要做的事，所以要留著。
        if (problem is not null || sender != ProblemFolder)
            ShowProblem(problem ?? "");
    }

    private void SaveAutoStart()
    {
        string? problem = null;
        if (AutoStart.CanChange)
        {
            try
            {
                if (AutoStartSwitch.IsChecked == true)
                    _autoStart.TurnOn();
                else
                    _autoStart.TurnOff();
            }
            // 在一般頁可以再改，所以不用留在這裡。
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or SecurityException)
            {
                ErrorLog.Write(ex);
                problem = Texts.Current.NotSaved(SafeFile.Reason(ex));
            }
        }
        Finished?.Invoke();
        if (problem is not null)
            Noticed?.Invoke(new Notice(problem));
    }
}
