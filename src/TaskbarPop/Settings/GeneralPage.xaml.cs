using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.Security;
using System.Windows;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Input;
using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.Shell;
using TaskbarPop.Update;

namespace TaskbarPop.Settings;

/// <summary>語言選單的一項。語言本身的名稱不翻譯，只有「跟隨系統」會跟著語言換。</summary>
internal sealed class LanguageOption(LanguageChoice choice, Func<string> name) : INotifyPropertyChanged
{
    public event PropertyChangedEventHandler? PropertyChanged;

    public LanguageChoice Choice => choice;

    public string Name => name();

    public void Refresh() => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(Name)));

    /// <summary>輔助工具用它當名稱。</summary>
    public override string ToString() => Name;
}

/// <summary>更新的按鈕與連結要做的事；測試時換掉，才不會啟動程式或打開瀏覽器。</summary>
/// <param name="Send">把要求交給背景程式，回傳有沒有送到。</param>
/// <param name="Open">打開網頁，第一個參數是連結的文字。成功時回 null，否則回要告訴使用者的話。</param>
internal sealed record UpdateActions(Func<PopRequest, Task<bool>> Send, Func<string, Uri, string?> Open)
{
    private static readonly TimeSpan AnswerTimeout = TimeSpan.FromSeconds(10);

    public static UpdateActions Real { get; } = new(
        request => Task.Run(() => SendOrStart(
            request, r => RequestPipe.Send(InstanceNames.ForResident().Pipe, r) is not null, StartBackground, AnswerTimeout)),
        (name, page) => AppLauncher.Launch(new PopItem(name, null, page.AbsoluteUri)).Message);

    /// <summary>背景程式沒有在執行就先啟動它，再等到它收下要求為止；太久沒有回應時回 false。</summary>
    internal static bool SendOrStart(PopRequest request, Func<PopRequest, bool> send, Action start, TimeSpan timeout)
    {
        if (send(request))
            return true;
        try
        {
            start();
        }
        catch (Win32Exception ex)
        {
            ErrorLog.Write(ex);
            return false;
        }
        var waiting = Stopwatch.StartNew();
        while (waiting.Elapsed < timeout)
        {
            if (send(request))
                return true;
        }
        return false;
    }

    private static void StartBackground()
    {
        using var process = Process.Start(new ProcessStartInfo(Environment.ProcessPath!) { ArgumentList = { "--background" } });
    }
}

/// <summary>一種更新狀態在畫面上的樣子。</summary>
/// <param name="Request">按下按鈕要送的要求；null 時按鈕停用。</param>
/// <param name="Link">狀態後面的連結；沒有時是 null。</param>
internal sealed record UpdateLook(string Status, string Button, PopRequest? Request, (string Text, Uri Page)? Link = null)
{
    /// <param name="installsItself">下載好的新版會不會自動安裝。</param>
    public static UpdateLook For(UpdateState state, bool installsItself, Texts texts)
    {
        var version = state.Version ?? "";
        (string, Uri)? notes = state.Manifest is null ? null : (texts.WhatsNew, UpdateAddresses.Official.NotesPage(version));
        (string, Uri) manual = (texts.DownloadManually, UpdateAddresses.Official.LatestPage);
        return state.Status switch
        {
            UpdateStatus.UpToDate => new(texts.UpToDate(TimeIn(texts, state.LastChecked!.Value)), texts.CheckForUpdates, PopRequest.CheckUpdate),
            UpdateStatus.Checking => new(texts.CheckingForUpdates, texts.CheckForUpdates, null),
            UpdateStatus.Downloading => new(texts.DownloadingUpdate(version, state.Percent), texts.Cancel, PopRequest.CancelUpdate, notes),
            UpdateStatus.Ready when installsItself => new(texts.UpdateReady(version), texts.UpdateNow, PopRequest.UpdateNow, notes),
            UpdateStatus.Available or UpdateStatus.Ready => new(texts.UpdateAvailable(version), texts.UpdateNow, PopRequest.UpdateNow, notes),
            UpdateStatus.Installing => new(texts.InstallingUpdate(version), texts.UpdateNow, null),
            UpdateStatus.CheckFailed => new(texts.UpdateCheckFailed, texts.TryAgain, PopRequest.CheckUpdate),
            UpdateStatus.DownloadFailed => new(texts.UpdateDownloadFailed, texts.TryAgain, PopRequest.UpdateNow, manual),
            UpdateStatus.InstallFailed => new(texts.UpdateInstallFailed(version), texts.TryAgain, PopRequest.UpdateNow, manual),
            _ => new(texts.NeverChecked, texts.CheckForUpdates, PopRequest.CheckUpdate),
        };
    }

    /// <summary>介面語言的短日期與短時間，不照 Windows 的地區設定。</summary>
    private static string TimeIn(Texts texts, DateTimeOffset time)
    {
        var language = Languages.All.First(l => l.Texts == texts).Choice;
        return time.ToLocalTime().ToString("g", CultureInfo.GetCultureInfo(Languages.ValueOf(language)));
    }
}

/// <summary>一般頁：語言、開機時自動啟動、切換到已開的視窗、打開捷徑資料夾與設定檔，以及更新。</summary>
internal sealed partial class GeneralPage : UserControl, IDisposable
{
    private readonly SettingsFiles _files;
    private readonly AutoStart _autoStart;
    private readonly LookSettings _look;
    private readonly UpdateActions _updateActions;
    private readonly Func<UpdateState, UpdateState> _checkWriter;
    // 沒有更新功能時是 null。
    private readonly FileWatch? _updateWatch;
    private readonly List<LanguageOption> _languages =
    [
        new(LanguageChoice.System, () => Texts.Current.UseSystemSetting),
        .. Languages.All.Select(l => new LanguageOption(l.Choice, () => l.Texts.OwnName)),
    ];
    private bool _refreshing;
    private UpdateState _update = new();
    private UpdateLook? _updateLook;
    // 正在等背景程式收下要求。
    private bool _sending;
    // 按鈕停用時焦點在上面，可以再按時要放回來。
    private bool _focusDue;
    private bool _disposed;

    /// <param name="checkWriter">測試用；預設照寫狀態的程序與安裝檔實際的情況。</param>
    public GeneralPage(
        GroupsSession session, SettingsFiles files, AutoStart autoStart, LookSettings look, LiveTexts texts, UpdateActions updateActions,
        Func<UpdateState, UpdateState>? checkWriter = null)
    {
        DataContext = texts;
        InitializeComponent();
        (_files, _autoStart, _look, _updateActions) = (files, autoStart, look, updateActions);
        _checkWriter = checkWriter ?? (state => state.IfWriterIsGone());
        if (files.UpdateState is { } state)
            _updateWatch = new FileWatch(state, RefreshUpdate);
        else
            AutoUpdateRow.Visibility = VersionRow.Visibility = Visibility.Collapsed;
        LanguageBox.ItemsSource = _languages;
        session.Changed += Refresh;
        look.Changed += Refresh;
        texts.PropertyChanged += (_, _) => RenameLanguages();
        Refresh();
    }

    public event Action<Notice>? Noticed;

    /// <summary>照目前的登錄與檔案更新。</summary>
    public void Refresh()
    {
        _refreshing = true;
        LanguageBox.SelectedIndex = _languages.FindIndex(l => l.Choice == _look.Current.Language);
        AutoStartSwitch.IsEnabled = AutoStart.CanChange;
        AutoStartSwitch.IsChecked = IsAutoStartOn();
        OpenWindowsSwitch.IsChecked = _look.Current.WhenRunning == RunningChoice.Switch;
        OpenGroups.IsEnabled = File.Exists(_files.Groups);
        AutoUpdateSwitch.IsChecked = _look.Current.AutoUpdate == AutoUpdateChoice.On;
        _refreshing = false;
        RefreshUpdate();
    }

    public void Dispose()
    {
        _disposed = true;
        _updateWatch?.Dispose();
    }

    private void RenameLanguages()
    {
        _refreshing = true;
        _languages.ForEach(l => l.Refresh());
        // 選單給輔助工具的文字在選的時候就決定了，改了名稱要重選一次。
        LanguageBox.SelectedIndex = -1;
        _refreshing = false;
        Refresh();
    }

    private void OnLanguageChosen(object sender, SelectionChangedEventArgs e)
    {
        if (!_refreshing && LanguageBox.SelectedItem is LanguageOption chosen)
            Save(() => PopSettings.SaveLanguage(_look.Path, chosen.Choice));
    }

    private void OnOpenWindowsSwitched(object sender, RoutedEventArgs e)
    {
        if (_refreshing)
            return;
        var choice = OpenWindowsSwitch.IsChecked == true ? RunningChoice.Switch : RunningChoice.Launch;
        Save(() => PopSettings.SaveWhenRunning(_look.Path, choice));
    }

    private void OnAutoUpdateSwitched(object sender, RoutedEventArgs e)
    {
        if (_refreshing)
            return;
        var choice = AutoUpdateSwitch.IsChecked == true ? AutoUpdateChoice.On : AutoUpdateChoice.Off;
        Save(() => PopSettings.SaveAutoUpdate(_look.Path, choice));
    }

    private void Save(Action save)
    {
        try
        {
            save();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            ErrorLog.Write(ex);
            Report(Texts.Current.NotSaved(SafeFile.Reason(ex)));
        }
        // 換語言由視窗處理；沒存成時，選單與開關要回到原本的樣子。
        _look.Reload();
        Refresh();
    }

    private bool IsAutoStartOn()
    {
        try
        {
            return _autoStart.IsOn;
        }
        catch (Exception ex) when (IsRegistryProblem(ex))
        {
            ErrorLog.Write(ex);
            return false;
        }
    }

    private void OnAutoStartSwitched(object sender, RoutedEventArgs e)
    {
        if (_refreshing)
            return;
        try
        {
            if (AutoStartSwitch.IsChecked == true)
                _autoStart.TurnOn();
            else
                _autoStart.TurnOff();
        }
        catch (Exception ex) when (IsRegistryProblem(ex))
        {
            ErrorLog.Write(ex);
            Report(Texts.Current.NotSaved(SafeFile.Reason(ex)));
        }
        // 沒有寫成時，開關要回到實際的狀態。
        Refresh();
    }

    private static bool IsRegistryProblem(Exception ex) => ex is IOException or UnauthorizedAccessException or SecurityException;

    private void OnOpenShortcuts(object sender, RoutedEventArgs e) => Report(OpenTarget.ShortcutsFolder(_files));

    private void OnOpenGroupsFile(object sender, RoutedEventArgs e) => Report(OpenTarget.GroupsFile(_files));

    /* ---------- 更新 ---------- */

    /// <summary>照背景程式寫的狀態更新；暫時讀不到時維持原樣，稍後再讀。</summary>
    private void RefreshUpdate()
    {
        // 關閉之前檔案的變動可能已經排入通知了。
        if (_updateWatch is null || _disposed)
            return;
        var before = _updateLook is null ? (UpdateStatus?)null : _update.Status;
        var now = UpdateState.TryRead(_files.UpdateState!);
        if (now is not null)
            _update = _checkWriter(now);
        // 安裝檔與寫狀態的程序結束時，狀態檔不一定會變。
        if (now is null || _update.Status == UpdateStatus.Installing)
            _updateWatch.TryAgainLater();

        _updateLook = UpdateLook.For(_update, _look.Current.AutoUpdate == AutoUpdateChoice.On, Texts.Current);
        VersionText.Text = Texts.Current.VersionLabel(UpdateVersion.Current);
        StatusText.Text = _updateLook.Status;
        UpdateButton.Content = _updateLook.Button;
        UpdateLink.Content = _updateLook.Link?.Text;
        UpdateLink.Visibility = _updateLook.Link is null ? Visibility.Collapsed : Visibility.Visible;
        ShowWhetherButtonWorks();
        // 下載的百分比一直在變，不用每次都唸。
        if (before is not null && before != _update.Status && IsVisible)
            UIElementAutomationPeer.CreatePeerForElement(StatusText).RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
    }

    private void ShowWhetherButtonWorks()
    {
        var works = !_sending && _updateLook!.Request is not null;
        _focusDue |= !works && UpdateButton.IsKeyboardFocused;
        UpdateButton.IsEnabled = works;
        ReturnFocus();
    }

    /// <summary>按鈕停用過又可以按了，就把焦點放回來；使用者已經移到別處時不動。視窗拿到焦點時也要呼叫。</summary>
    public void ReturnFocus()
    {
        // 焦點離開停用的按鈕後會停在視窗；視窗不在前景時是 null，這時放焦點會啟用視窗。
        if (!_focusDue || Keyboard.FocusedElement is not { } focused)
            return;
        if (focused != UpdateButton && focused is not Window)
            _focusDue = false;
        else if (UpdateButton.IsEnabled)
        {
            // 移動焦點時會再進來一次，所以要先改。
            _focusDue = false;
            UpdateButton.Focus();
        }
    }

    // async void：意料外的例外會交給 DispatcherUnhandledException 記錄並顯示。
    private async void OnUpdate(object sender, RoutedEventArgs e)
    {
        if (_sending || _updateLook?.Request is not { } request)
            return;
        _sending = true;
        ShowWhetherButtonWorks();
        bool sent;
        try
        {
            sent = await _updateActions.Send(request);
        }
        finally
        {
            _sending = false;
            ShowWhetherButtonWorks();
        }
        // 送到之後的結果由背景程式寫進狀態檔。
        if (!sent)
            Report(Texts.Current.BackgroundNotResponding);
    }

    private void OnUpdateLink(object sender, RoutedEventArgs e)
    {
        if (_updateLook?.Link is { } link)
            Report(_updateActions.Open(link.Text, link.Page));
    }

    private void Report(string? problem)
    {
        if (problem is not null)
            Noticed?.Invoke(new Notice(problem));
    }
}
