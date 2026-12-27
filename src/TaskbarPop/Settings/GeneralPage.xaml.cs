using System.ComponentModel;
using System.Security;
using System.Windows;
using System.Windows.Controls;
using TaskbarPop.Core;
using TaskbarPop.Host;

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

/// <summary>一般頁：語言、開機時自動啟動、切換到已開的視窗，以及打開捷徑資料夾與設定檔。</summary>
internal sealed partial class GeneralPage : UserControl
{
    private readonly SettingsFiles _files;
    private readonly AutoStart _autoStart;
    private readonly LookSettings _look;
    private readonly List<LanguageOption> _languages =
    [
        new(LanguageChoice.System, () => Texts.Current.UseSystemSetting),
        .. Languages.All.Select(l => new LanguageOption(l.Choice, () => l.Texts.OwnName)),
    ];
    private bool _refreshing;

    public GeneralPage(GroupsSession session, SettingsFiles files, AutoStart autoStart, LookSettings look, LiveTexts texts)
    {
        DataContext = texts;
        InitializeComponent();
        (_files, _autoStart, _look) = (files, autoStart, look);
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
        _refreshing = false;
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

    private void Report(string? problem)
    {
        if (problem is not null)
            Noticed?.Invoke(new Notice(problem));
    }
}
