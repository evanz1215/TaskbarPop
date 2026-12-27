using System.Windows;

namespace TaskbarPop.UI;

/// <summary>展開的起點，座標都是實體像素。Button 是工作列上的按鈕範圍。</summary>
internal sealed record PopAnchor(Point IconCenter, double TaskbarTop, Rect Button, ScreenInfo Screen)
{
    private const double DefaultTaskbarHeight = 48;

    public static PopAnchor FromButton(Rect button, ScreenInfo screen) => new(
        new Point(button.X + button.Width / 2, button.Y + button.Height / 2), TaskbarTopOf(screen), button, screen);

    /// <summary>找不到按鈕時，把滑鼠正下方的工作列當成按鈕，圖示在工作列裡是垂直置中的。</summary>
    public static PopAnchor FromCursor(Point cursor, ScreenInfo screen)
    {
        var top = TaskbarTopOf(screen);
        var side = screen.Bounds.Bottom - top;
        return new PopAnchor(
            new Point(cursor.X, top + side / 2), top, new Rect(cursor.X - side / 2, top, side, side), screen);
    }

    // 工作列設成自動隱藏時，工作區會一直延伸到螢幕底部。
    private static double TaskbarTopOf(ScreenInfo screen) => screen.Work.Bottom < screen.Bounds.Bottom
        ? screen.Work.Bottom
        : screen.Bounds.Bottom - DefaultTaskbarHeight * screen.Scale;
}
