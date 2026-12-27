using System.Windows;
using System.Windows.Media;
using TaskbarPop.Core;

namespace TaskbarPop.UI;

/// <summary>
/// 視窗的實體像素範圍，以及內容在視窗裡的位置（DIP，原點是視窗左上角）。
/// 視窗下緣就是工作列上緣，所以 Icon 會落在視窗下方，項目才會像從工作列後方冒出。
/// </summary>
internal sealed record FanFrame(
    Int32Rect Pixels, double Scale, Point Icon, IReadOnlyList<Point> Centers, IReadOnlyList<FanArc> Arcs)
{
    // 名稱比項目寬，左右要多留；上方要放得下名稱。
    private const double SidePadding = 60;
    private const double TopPadding = 24;
    // 最上面的項目上方還要放得下停留提示：名稱 24 與間隔 4、提示 19、間隔 2。
    private const double HintPadding = 49;

    public double Width => Pixels.Width / Scale;
    public double Height => Pixels.Height / Scale;

    public static FanFrame Compute(int count, PopAnchor anchor)
    {
        var (icon, screen, scale) = (anchor.IconCenter, anchor.Screen, anchor.Screen.Scale);
        var layout = FanLayout.Compute(count, icon.X / scale, screen.Work.Left / scale, screen.Work.Right / scale);

        // 靠邊平移後，圖示可能在整組的範圍外，視窗仍要包含彈出的起點。
        var reach = FanLayout.ItemDiameter / 2;
        var farthest = Farthest(layout, (icon.Y - anchor.TaskbarTop) / scale);
        var left = Math.Min(Math.Min(layout.Bounds.Left, -reach) - SidePadding, farthest.Left);
        var right = Math.Max(Math.Max(layout.Bounds.Right, reach) + SidePadding, farthest.Right);
        var top = Math.Min(layout.Bounds.Top - TopPadding, farthest.Top);
        var pixelLeft = (int)Math.Max(Math.Floor(icon.X + left * scale), screen.Bounds.Left);
        var pixelRight = (int)Math.Min(Math.Ceiling(icon.X + right * scale), screen.Bounds.Right);
        var pixelBottom = (int)Math.Round(anchor.TaskbarTop);
        var bodyTop = (int)Math.Max(pixelBottom - Math.Ceiling(-top * scale), screen.Bounds.Top);
        var hintTop = pixelBottom - Math.Ceiling((HintPadding + reach - layout.Items.Min(p => p.Y)) * scale);
        var pixelTop = (int)Math.Max(Math.Min(bodyTop, hintTop), screen.Bounds.Top);

        var iconX = (icon.X - pixelLeft) / scale;
        var taskbarY = (pixelBottom - pixelTop) / scale;
        // 先照加高前的高度對齊像素再往下移，加高才不會讓項目在螢幕上差 1 像素。
        var (bodyY, raised) = ((pixelBottom - bodyTop) / scale, (bodyTop - pixelTop) / scale);
        return new FanFrame(
            new Int32Rect(pixelLeft, pixelTop, pixelRight - pixelLeft, pixelBottom - pixelTop),
            scale,
            new Point(iconX, (icon.Y - pixelTop) / scale),
            [.. layout.Items.Select(p => new Point(Snap(iconX + p.X, scale), Snap(bodyY + p.Y, scale) + raised))],
            [.. layout.Arcs.Select(a => a with { Center = new Point(iconX + a.Center.X, taskbarY + a.Center.Y) })]);
    }

    /// <summary>
    /// 扇形底板與項目（都含邊）彈得最遠時的範圍，座標同 FanLayoutResult。
    /// 不管目前的手感與風格都用同一個範圍，展開時換風格才不用改視窗大小。
    /// </summary>
    private static Rect Farthest(FanLayoutResult layout, double iconY)
    {
        // 圓形底滑過時有 2 的邊，比扇形底板還寬。
        var half = Math.Max(PopTheme.PlateWidth / 2 + 1, FanLayout.ItemDiameter / 2 + 2);
        // 個數是偶數時，弧的最高點在兩個項目中間，比項目還高。
        var plate = new Rect(
            new Point(layout.Items.Min(p => p.X) - half, layout.Arcs.Min(a => a.Center.Y - a.Radius) - half),
            new Point(layout.Items.Max(p => p.X) + half, 0));
        var fromIcon = Matrix.Identity;
        fromIcon.ScaleAt(PopSpring.Farthest, PopSpring.Farthest, 0, iconY);
        return Rect.Transform(plate, fromIcon);
    }

    /// <summary>對齊整數像素，靜止時的圖示才不會糊。</summary>
    public static double Snap(double value, double scale) => Math.Round(value * scale) / scale;
}
