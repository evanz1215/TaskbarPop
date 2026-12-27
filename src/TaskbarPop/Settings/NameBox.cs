using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;

namespace TaskbarPop.Settings;

/// <summary>
/// 群組與 App 的名稱欄：邊打邊回報可以存的名稱。清空時回報原本的名稱，離開欄位後也還原成它。
/// </summary>
internal sealed class NameBox : TextBox
{
    public static readonly DependencyProperty SavedNameProperty = DependencyProperty.Register(
        nameof(SavedName), typeof(string), typeof(NameBox),
        new PropertyMetadata("", (box, e) => ((NameBox)box).Show((string)e.NewValue)));

    private string _original = "";
    private bool _composing;
    private bool _showing;

    public NameBox()
    {
        // 衍生的型別不會自動套用 TextBox 的樣式。
        SetResourceReference(StyleProperty, typeof(TextBox));
        VerticalContentAlignment = VerticalAlignment.Center;
        TextCompositionManager.AddPreviewTextInputStartHandler(this, (_, _) => _composing = true);
    }

    /// <summary>可以存的名稱變了，還在輸入中。</summary>
    public event EventHandler? Edited;

    /// <summary>離開欄位，而且名稱和進來時不同。</summary>
    public event EventHandler? Renamed;

    /// <summary>一開始的名稱，給範本繫結用。</summary>
    public string SavedName
    {
        get => (string)GetValue(SavedNameProperty);
        set => SetValue(SavedNameProperty, value);
    }

    /// <summary>可以存的名稱，不會是空的。</summary>
    public string EditedName => Text.Trim() is { Length: > 0 } name ? name : _original;

    /// <summary>換成另一個名稱，不算使用者的輸入。</summary>
    public void Show(string name)
    {
        _original = name;
        _composing = false;
        _showing = true;
        Text = name;
        _showing = false;
    }

    public override void OnApplyTemplate()
    {
        base.OnApplyTemplate();
        // 內建的清除鈕和旁邊的移除鈕長得一樣，容易按錯。
        if (GetTemplateChild("DeleteButton") is UIElement clear)
            clear.Visibility = Visibility.Collapsed;
    }

    protected override void OnTextChanged(TextChangedEventArgs e)
    {
        base.OnTextChanged(e);
        Report();
    }

    // 注音選字途中的內容不能存；選好或取消後才會到這裡，這時文字可能還沒放進欄位。
    protected override void OnPreviewTextInput(TextCompositionEventArgs e)
    {
        base.OnPreviewTextInput(e);
        _composing = false;
        Dispatcher.BeginInvoke(Report);
    }

    protected override void OnGotKeyboardFocus(KeyboardFocusChangedEventArgs e)
    {
        base.OnGotKeyboardFocus(e);
        _original = EditedName;
    }

    protected override void OnLostKeyboardFocus(KeyboardFocusChangedEventArgs e)
    {
        base.OnLostKeyboardFocus(e);
        _composing = false;
        Report();
        var (before, name) = (_original, EditedName);
        Show(name);
        if (name != before)
            Renamed?.Invoke(this, EventArgs.Empty);
    }

    private void Report()
    {
        if (!_composing && !_showing)
            Edited?.Invoke(this, EventArgs.Empty);
    }
}
