using System.Windows;
using System.Windows.Controls;
using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.UI;

namespace TaskbarPop.Settings;

/// <summary>外觀頁：選風格、動畫手感與主題，選了就存，並在旁邊播給使用者看。</summary>
internal sealed partial class LookPage : UserControl
{
    private readonly GroupsSession _session;
    private readonly LookSettings _look;
    private PopSettings? _shown;
    private bool _marking;
    private bool _saving;

    /// <param name="themeKey">Windows 記錄深淺色的機碼。</param>
    public LookPage(
        GroupsSession session, LookSettings look, LiveTexts texts, StaThread shell, string themeKey = PopTheme.PersonalizeKey)
    {
        DataContext = texts;
        InitializeComponent();
        (_session, _look) = (session, look);
        StageHost.Child = Stage = new PreviewStage(shell, themeKey);
        look.Changed += OnLookChanged;
        session.Changed += Refresh;
        session.IconsChanged += Refresh;
    }

    public event Action<Notice>? Noticed;

    public PreviewStage Stage { get; }

    /// <summary>只有這一頁會用到的設定；換語言或改了點開著的 App 時要做什麼都不會變，預覽才不會重畫或重播。</summary>
    private PopSettings Look => _look.Current with { Language = LanguageChoice.System, WhenRunning = RunningChoice.Switch };

    /// <summary>切換到這一頁時呼叫，預覽會播一次。</summary>
    public void Enter()
    {
        _look.Reload();
        Mark();
        ShowPreview(play: true);
    }

    /// <summary>群組或系統的深淺色可能變了；都沒變就不動。</summary>
    public void Refresh()
    {
        if (IsVisible)
            ShowPreview(play: false);
    }

    private void OnLookChanged()
    {
        // 自己存檔時由 Save 處理，預覽才不會重播兩次。
        if (_saving || Look == _shown)
            return;
        KeepPlace();
        Mark();
        if (IsVisible)
            ShowPreview(play: true);
    }

    /// <summary>主題剛換時，重做範本會讓選項捲回最上面，看不到剛才選的那一個。</summary>
    private void KeepPlace()
    {
        var offset = Options.VerticalOffset;
        UpdateLayout();
        Options.ScrollToVerticalOffset(offset);
    }

    private void Mark()
    {
        _marking = true;
        _shown = Look;
        Choice(Styles, (int)_shown.Style).IsChecked = true;
        Choice(Feels, (int)_shown.Feel).IsChecked = true;
        Choice(Themes, (int)_shown.Theme).IsChecked = true;
        _marking = false;
    }

    private static RadioButton Choice(Panel choices, int index) => (RadioButton)choices.Children[index];

    private void OnStyleChosen(object sender, RoutedEventArgs e) =>
        Save(() => PopSettings.SaveStyle(_look.Path, (PopStyle)Styles.Children.IndexOf((UIElement)e.OriginalSource)));

    private void OnFeelChosen(object sender, RoutedEventArgs e) =>
        Save(() => PopSettings.SaveFeel(_look.Path, (PopFeel)Feels.Children.IndexOf((UIElement)e.OriginalSource)));

    private void OnThemeChosen(object sender, RoutedEventArgs e) =>
        Save(() => PopSettings.SaveTheme(_look.Path, (ThemeChoice)Themes.Children.IndexOf((UIElement)e.OriginalSource)));

    private void Save(Action save)
    {
        if (_marking)
            return;
        try
        {
            save();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            ErrorLog.Write(ex);
            Noticed?.Invoke(new Notice(Texts.Current.NotSaved(SafeFile.Reason(ex))));
        }
        // 沒存成時回到檔案的內容；其他欄可能剛在別處改過，也一起更新。
        _saving = true;
        _look.Reload();
        _saving = false;
        KeepPlace();
        Mark();
        ShowPreview(play: true);
    }

    private void OnPlayAgain(object sender, RoutedEventArgs e) => ShowPreview(play: true);

    private void ShowPreview(bool play)
    {
        var group = _session.Selected is { Items.Count: > 0 } selected ? selected : _session.Groups.FirstOrDefault(g => g.Items.Count > 0);
        Stage.Show(group, Look, play);
    }
}
