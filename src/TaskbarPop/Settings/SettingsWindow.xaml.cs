using System.ComponentModel;
using System.Windows;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;
using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.Shell;
using TaskbarPop.UI;

namespace TaskbarPop.Settings;

/// <summary>設定視窗：左側導覽、目前的頁面、加入 App 的面板、第一次的歡迎畫面與下方的提示。</summary>
internal sealed partial class SettingsWindow : Window
{
    // 釘選與取消釘選時 Windows 會改它。只當成該重查的訊號，不讀內容。
    private const string TaskbandKey = @"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband";

    private static readonly TimeSpan NoticeTime = TimeSpan.FromSeconds(7);
    // 要照著說明到別的視窗操作。
    private static readonly TimeSpan FolderNoticeTime = TimeSpan.FromSeconds(30);

    private readonly SettingsFiles _files;
    private readonly AutoStart _autoStart;
    private readonly string _taskbandKey;
    private readonly string _themeKey;
    private readonly Action? _startBackground;
    private readonly Func<IReadOnlyList<PopItem>> _listApps;
    private readonly Func<bool> _isForeground;
    private readonly UpdateActions _updateActions;
    private readonly GroupsSession _session;
    private readonly StaThread _shell = new("TaskbarPop 圖示");
    private readonly AppIcons _icons;
    private readonly DispatcherTimer _noticeTimer = new() { Interval = NoticeTime };
    private readonly List<RegistryWatch> _registry = [];
    private readonly LiveTexts _texts = new();
    private LookSettings? _look;
    private GroupsPage? _groupsPage;
    private LookPage? _lookPage;
    private GeneralPage? _generalPage;
    private AppPicker? _picker;
    private WelcomePage? _welcome;
    private Action? _undo;
    private bool _offersFolder;
    private bool _exiting;
    private ThemeChoice _theme;

    /// <param name="startBackground">有給時，還沒有 groups.json 就先顯示歡迎畫面；已經有的話直接呼叫。</param>
    public SettingsWindow(Action? startBackground = null)
        : this(startBackground, Windows10Pin.IsNeeded ? new Windows10Pin(AppPaths.StartMenuFolder, Windows10Pin.PinnedFolder) : null)
    {
    }

    private SettingsWindow(Action? startBackground, Windows10Pin? windows10)
        : this(SettingsFiles.ForCurrentUser(), windows10 is null ? TaskbarLocator.PinStateAsync : windows10.PinStateAsync,
            windows10 is null ? new TaskbarPin() : windows10, startBackground: startBackground)
    {
    }

    /// <summary>除了決定語言，這裡還不讀檔案，顯示視窗時才讀。登錄的位置沒有指定時就是真的位置。</summary>
    /// <param name="taskbandKey">工作列釘選的項目變動時會改的機碼。</param>
    /// <param name="themeKey">Windows 記錄深淺色的機碼。</param>
    /// <param name="listApps">列出已安裝的 App，在背景的 STA 執行緒呼叫。</param>
    /// <param name="isForeground">這個視窗是不是在前景；沒有指定時問 Windows。</param>
    /// <param name="updateActions">一般頁的更新按鈕與連結要做的事；沒有指定時是真的。</param>
    public SettingsWindow(
        SettingsFiles files, Func<string, Task<PinState>> findPin, ITaskbarPin? taskbar = null,
        AutoStart? autoStart = null, string taskbandKey = TaskbandKey, string themeKey = PopTheme.PersonalizeKey,
        Action? startBackground = null, Func<IReadOnlyList<PopItem>>? listApps = null, Func<bool>? isForeground = null,
        UpdateActions? updateActions = null)
    {
        _files = files;
        _autoStart = autoStart ?? AutoStart.ForCurrentUser();
        (_taskbandKey, _themeKey) = (taskbandKey, themeKey);
        (_startBackground, _listApps) = (startBackground, listApps ?? AppCatalog.List);
        _isForeground = isForeground ?? (() => NativeMethods.GetForegroundWindow() == new WindowInteropHelper(this).Handle);
        _updateActions = updateActions ?? UpdateActions.Real;
        _session = new GroupsSession(files, findPin, taskbar, _isForeground);
        _icons = new AppIcons(_shell);
        DataContext = _texts;
        InitializeComponent();
        ApplyTheme(ThemeChoice.System);
        ApplyFont();
        _session.Noticed += notice =>
        {
            // 下方的提示會蓋住歡迎畫面的按鈕，所以由它自己顯示。
            if (_welcome is not null)
                _welcome.ShowProblem(notice.Text, notice.OffersFolder);
            else
                ShowNotice(notice);
        };
        _session.Changed += DropWhatNoLongerApplies;
        _noticeTimer.Tick += (_, _) => HideNotice();
    }

    /// <summary>選到的群組；顯示視窗之前是要選到的群組，沒有指定過時是 null。</summary>
    public string? SelectedGroupId => _session.SelectedId;

    /// <summary>正在選檔案；這個對話框關掉之前，程式不會自己結束。</summary>
    public bool IsBrowsing => _groupsPage is { IsBrowsing: true };

    /// <summary>把視窗帶到最前面；有指定群組就選到那一組，沒有就維持原本的選擇。</summary>
    public void Reveal(string? groupId)
    {
        ShowGroup(groupId);
        if (WindowState == WindowState.Minimized)
            SystemCommands.RestoreWindow(this);
        Activate();
        NativeMethods.SetForegroundWindow(new WindowInteropHelper(this).Handle);
        // Windows 可能不讓視窗到前景，那就等使用者切換過來。
        if (_isForeground())
            _welcome?.TakeFocus();
    }

    /// <summary>不帶到前面。歡迎畫面開著時留在目前的步驟。</summary>
    internal void ShowGroup(string? groupId)
    {
        if (groupId is null || _welcome is not null)
            return;
        // 可能是剛在別處加的群組，先看檔案有沒有變。
        _session.CheckFile();
        if (_picker?.GroupId != groupId)
            ClosePicker();
        Nav.SelectedIndex = 0;
        _session.Select(groupId);
    }

    /// <summary>收到結束要求。和使用者按關閉一樣會先存檔，但是沒有存成也照樣關閉。</summary>
    public void CloseForExit()
    {
        _exiting = true;
        Close();
    }

    protected override void OnSourceInitialized(EventArgs e)
    {
        base.OnSourceInitialized(e);
        ApplyTitleBar();
        // 先開始看再讀，中間的變動才不會漏掉。
        WatchRegistry();
        // 沒開過外觀頁或一般頁時，主題與語言也要跟著檔案換。
        _look = new LookSettings(_files.Settings);
        _look.Changed += OnLookChanged;
        _look.Reload();
        _session.Open();
        _groupsPage = new GroupsPage(_session, _files, _icons, _texts);
        _groupsPage.PickRequested += OpenPicker;
        _groupsPage.Noticed += ShowNotice;
        ShowPage();
        if (_startBackground is null)
            return;
        // 決定要不要歡迎畫面之後，別處可能剛好建立了檔案。
        if (File.Exists(_files.Groups))
            _startBackground();
        else
            OpenWelcome(_startBackground);
    }

    /// <summary>視窗開在旁邊時，在工作管理員、工作列或 Windows 設定裡改的也要馬上出現。</summary>
    private void WatchRegistry()
    {
        foreach (var key in _autoStart.Keys)
            _registry.Add(new RegistryWatch(key, () => _generalPage?.Refresh()));
        _registry.Add(new RegistryWatch(_taskbandKey, _session.TaskbarChanged));
        _registry.Add(new RegistryWatch(_themeKey, OnWindowsThemeChanged));
    }

    private void OnWindowsThemeChanged()
    {
        ApplyTitleBar();
        _lookPage?.Refresh();
    }

    protected override void OnActivated(EventArgs e)
    {
        base.OnActivated(e);
        _session.CheckFile();
        // 平常登錄變動時就會更新，這裡再查一次，以防沒有收到通知。
        _session.CheckPin();
        _generalPage?.Refresh();
        _lookPage?.Refresh();
    }

    /// <summary>視窗或裡面的任何控制項拿到焦點，包括回到前景時。</summary>
    protected override void OnGotKeyboardFocus(KeyboardFocusChangedEventArgs e)
    {
        base.OnGotKeyboardFocus(e);
        _welcome?.FocusIfDue();
        _generalPage?.ReturnFocus();
    }

    protected override void OnDeactivated(EventArgs e)
    {
        base.OnDeactivated(e);
        _session.SaveNow();
    }

    protected override void OnClosing(CancelEventArgs e)
    {
        base.OnClosing(e);
        _session.FinishIconChanges();
        if (!_session.SaveNow())
        {
            // 提示要看得到，使用者才知道剛才的改動沒有存；再按一次就會關閉。
            if (!_exiting)
            {
                e.Cancel = true;
                return;
            }
            ErrorLog.Write(new IOException($"結束前沒有存成：{NoticeText.Text}"));
        }
        _session.WaitForShortcuts();
    }

    protected override void OnClosed(EventArgs e)
    {
        foreach (var watch in _registry)
            watch.Dispose();
        _session.Close();
        _generalPage?.Dispose();
        _look?.Dispose();
        base.OnClosed(e);
    }

    private void OnLookChanged()
    {
        ApplyTheme(_look!.Current.Theme);
        // 順序不能換：畫面與錯誤都從 Texts.Current 取文字，捷徑最後才處理。
        Texts.Use(_look.Current.Language);
        if (!_texts.Refresh())
            return;
        ApplyFont();
        if (NoticeBar.Visibility == Visibility.Visible)
            ShowNoticeButton();
        _session.LanguageChanged();
    }

    /// <summary>照目前的語言換字型，裡面的文字都會跟著換；圖示自己指定了字型，不受影響。</summary>
    private void ApplyFont()
    {
        if (Languages.FontFor(Texts.Current) is { } name)
        {
            var font = new FontFamily(name);
            FontFamily = font;
            // 工具提示不跟著視窗的字型，它的樣式用的是這個系統資源。
            // 不能放在視窗的 Resources：那裡一有變動，WPF 就會重算 ThemeMode。
            Root.Resources[SystemFonts.StatusFontFamilyKey] = font;
        }
        else
        {
            ClearValue(FontFamilyProperty);
            Root.Resources.Remove(SystemFonts.StatusFontFamilyKey);
        }
    }

#pragma warning disable WPF0001 // 內建的 Windows 11 樣式還標示為實驗性質。
    private void ApplyTheme(ThemeChoice choice)
    {
        var mode = choice switch
        {
            ThemeChoice.Light => ThemeMode.Light,
            ThemeChoice.Dark => ThemeMode.Dark,
            _ => ThemeMode.System,
        };
        // 設成一樣的值，WPF 也會重做整個視窗的範本。
        if (ThemeMode != mode)
            ThemeMode = mode;
        _theme = choice;
        ApplyTitleBar();
    }
#pragma warning restore WPF0001

    /// <summary>WPF 在 Windows 10 不會換標題列的顏色，要自己設定；Windows 11 由 WPF 處理。</summary>
    private void ApplyTitleBar()
    {
        var window = new WindowInteropHelper(this).Handle;
        if (window != 0 && Windows10Pin.IsNeeded)
            NativeMethods.UseDarkTitleBar(window, PopTheme.IsDarkWindow(_theme, _themeKey) && !SystemParameters.HighContrast);
    }

    private void OnPageSelected(object sender, SelectionChangedEventArgs e)
    {
        // 載入 XAML 與換掉群組清單時也會收到，那時還沒有頁面，或不是導覽在變。
        if (e.OriginalSource != Nav || _groupsPage is null)
            return;
        _session.SaveNow();
        ShowPage();
    }

    private void ShowPage()
    {
        switch (Nav.SelectedIndex)
        {
            case 0:
                PageHost.Content = _groupsPage;
                break;
            case 1:
                if (_lookPage is null)
                {
                    _lookPage = new LookPage(_session, _look!, _texts, _shell, _themeKey);
                    _lookPage.Noticed += ShowNotice;
                }
                PageHost.Content = _lookPage;
                _lookPage.Enter();
                break;
            default:
                if (_generalPage is null)
                {
                    _generalPage = new GeneralPage(_session, _files, _autoStart, _look!, _texts, _updateActions);
                    _generalPage.Noticed += ShowNotice;
                }
                PageHost.Content = _generalPage;
                _generalPage.Refresh();
                break;
        }
    }

    /* ---------- 加入 App 的面板 ---------- */

    private async void OpenPicker()
    {
        if (_picker is not null || _session.Selected is not { } group)
            return;
        var picker = _picker = new AppPicker(group, _texts);
        picker.Closed += apps =>
        {
            ClosePicker();
            if (apps.Count > 0)
                _session.AddApps(apps);
            _groupsPage!.FocusAfterPicking();
        };
        Main.IsHitTestVisible = false;
        Overlay.Content = picker;

        var installed = await ListApps();
        // 等待時檔案可能在別處改過，用現在的內容決定哪些已經加入。
        if (_picker == picker && _session.Selected is { } current)
            picker.Show(new PickList(installed, current, _icons));
    }

    /// <summary>清單讀不到時是空的：仍然可以瀏覽檔案或自己建立群組，畫面會這樣說明。</summary>
    private async Task<IReadOnlyList<PopItem>> ListApps()
    {
        try
        {
            return await _shell.Run(_listApps);
        }
        // Shell 的 HRESULT 會被轉成各種例外型別。
        catch (Exception ex)
        {
            ErrorLog.Write(ex);
            return [];
        }
    }

    private void ClosePicker()
    {
        _picker = null;
        Overlay.Content = null;
        Main.IsHitTestVisible = true;
    }

    /// <summary>檔案在別處改過後，面板的群組可能不在了；設定檔有錯時也不能復原。</summary>
    private void DropWhatNoLongerApplies()
    {
        if (_picker is not null && _session.Selected?.Id != _picker.GroupId)
            ClosePicker();
        if (_undo is not null && _session.Errors.Count > 0)
            HideNotice();
    }

    /* ---------- 歡迎畫面 ---------- */

    // async void：意料外的例外會交給 DispatcherUnhandledException 記錄並顯示。
    private async void OpenWelcome(Action startBackground)
    {
        var welcome = _welcome = new WelcomePage(_session, _files, _autoStart, _icons, _texts, startBackground, _isForeground);
        welcome.Finished += CloseWelcome;
        welcome.Noticed += ShowNotice;
        // 後面的頁面不能操作，按 Tab 也不能過去。
        Main.IsEnabled = false;
        Overlay.Content = welcome;
        welcome.Show(await ListApps());
    }

    private void CloseWelcome()
    {
        var hadFocus = _welcome!.IsKeyboardFocusWithin;
        _welcome = null;
        Overlay.Content = null;
        Main.IsEnabled = true;
        // 剛才可能釘選了，群組頁的勾選要照現在的情況。
        _session.CheckPin();
        if (hadFocus)
            ((ListBoxItem)Nav.SelectedItem).Focus();
    }

    /* ---------- 下方的提示 ---------- */

    private void ShowNotice(Notice notice)
    {
        (_undo, _offersFolder) = (notice.Undo, notice.OffersFolder);
        NoticeText.Text = notice.Text;
        ShowNoticeButton();
        NoticeBar.Visibility = Visibility.Visible;
        _noticeTimer.Stop();
        _noticeTimer.Interval = _offersFolder ? FolderNoticeTime : NoticeTime;
        _noticeTimer.Start();
        UIElementAutomationPeer.CreatePeerForElement(NoticeText).RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
    }

    private void ShowNoticeButton() => NoticeButton.Content =
        _offersFolder ? Texts.Current.OpenFolder : _undo is null ? Texts.Current.Ok : Texts.Current.Undo;

    private void HideNotice()
    {
        _noticeTimer.Stop();
        _undo = null;
        NoticeBar.Visibility = Visibility.Collapsed;
    }

    private void OnNoticeButton(object sender, RoutedEventArgs e)
    {
        if (_offersFolder)
        {
            // 說明裡寫了打開之後要做的事，所以留著，重新計時。
            _noticeTimer.Stop();
            _noticeTimer.Start();
            if (OpenTarget.ShortcutsFolder(_files) is { } problem)
                ShowNotice(new Notice(problem));
            return;
        }
        var undo = _undo;
        HideNotice();
        undo?.Invoke();
    }
}
