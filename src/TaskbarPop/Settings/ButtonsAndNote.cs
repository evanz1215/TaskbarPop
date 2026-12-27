using System.Windows;
using System.Windows.Controls;

namespace TaskbarPop.Settings;

/// <summary>
/// 左邊是一排按鈕（Panel），右邊是一小段文字。
/// 剩下的寬度放不下最寬的按鈕時，文字換到按鈕下面。
/// </summary>
internal sealed class ButtonsAndNote : Panel
{
    private bool _below;

    private Panel Buttons => (Panel)InternalChildren[0];

    private UIElement Note => InternalChildren[1];

    protected override Size MeasureOverride(Size available)
    {
        Note.Measure(available);
        // 先不限制寬度，才知道每個按鈕原本多寬。
        Buttons.Measure(new Size(double.PositiveInfinity, available.Height));
        var widest = Buttons.Children.Cast<UIElement>().Max(b => b.DesiredSize.Width);
        var beside = Math.Max(0, available.Width - Note.DesiredSize.Width);
        _below = widest > beside;
        Buttons.Measure(new Size(_below ? available.Width : beside, available.Height));

        var (buttons, note) = (Buttons.DesiredSize, Note.DesiredSize);
        return _below
            ? new Size(Math.Max(buttons.Width, note.Width), buttons.Height + note.Height)
            : new Size(buttons.Width + note.Width, Math.Max(buttons.Height, note.Height));
    }

    protected override Size ArrangeOverride(Size final)
    {
        var (buttons, note) = (Buttons.DesiredSize, Note.DesiredSize);
        var left = Math.Max(0, final.Width - note.Width);
        Buttons.Arrange(_below ? new Rect(0, 0, final.Width, buttons.Height) : new Rect(0, 0, left, final.Height));
        Note.Arrange(_below ? new Rect(left, buttons.Height, note.Width, note.Height) : new Rect(left, 0, note.Width, final.Height));
        return final;
    }
}
