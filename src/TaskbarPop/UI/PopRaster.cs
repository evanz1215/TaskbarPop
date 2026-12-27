using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;
using TaskbarPop.Core;

namespace TaskbarPop.UI;

/// <summary>
/// 把底板、陰影與圖示依螢幕縮放先畫成點陣圖，動畫時只要搬動圖片。
/// 尺寸單位是 DIP；邊長都取偶數像素，中心才會落在整數像素上。
/// </summary>
internal static class PopRaster
{
    public const double DiscSide = 106;
    public const double BareIconSide = 74;

    private const double Radius = FanLayout.ItemDiameter / 2;

    private const double FlatRadius = PopTheme.PlateWidth / 2 - 4;

    // 兩圈的底板相隔 18，多蓋住兩邊各 2。
    private const double BetweenWidth = FanLayout.OuterRadius - FanLayout.InnerRadius - PopTheme.PlateWidth + 4;

    public static int EvenPixels(double size, double scale) => 2 * (int)Math.Round(size * scale / 2);

    /// <summary>圓形底：外圈 edge 寬度的邊，加上陰影。</summary>
    public static BitmapSource Disc(Color fill, Color edge, double edgeWidth, double scale)
    {
        var side = EvenPixels(DiscSide, scale);
        return Render(side, side, scale, Shadow(4, 18, 0.4, scale), context =>
        {
            var center = new Point(side / scale / 2, side / scale / 2);
            context.DrawEllipse(Brush(edge), null, center, Radius + edgeWidth, Radius + edgeWidth);
            context.DrawEllipse(Brush(fill), null, center, Radius, Radius);
        });
    }

    /// <summary>沒有邊和陰影的圓，放在扇形底板上用，比底板窄才不會凸出去。</summary>
    public static BitmapSource FlatDisc(Color fill, double scale)
    {
        var side = EvenPixels(DiscSide, scale);
        return Render(side, side, scale, null, context =>
            context.DrawEllipse(Brush(fill), null, new Point(side / scale / 2, side / scale / 2), FlatRadius, FlatRadius));
    }

    public static BitmapSource Icon(BitmapSource icon, PopStyle style, double scale)
    {
        var bare = style == PopStyle.Bare;
        var size = EvenPixels(PopTheme.IconSize(style), scale) / scale;
        var side = bare ? EvenPixels(BareIconSide, scale) : EvenPixels(PopTheme.IconSize(style), scale);
        var inset = (side / scale - size) / 2;
        return Render(side, side, scale, bare ? Shadow(2, 8, 0.45, scale) : null,
            context => context.DrawImage(icon, new Rect(inset, inset, size, size)));
    }

    public static BitmapSource Plate(FanFrame frame, PopPalette palette)
    {
        const double width = PopTheme.PlateWidth;
        FanArc[] between = frame.Arcs.Count > 1 ? [Between(frame.Arcs[0], frame.Arcs[1])] : [];
        return Render(frame.Pixels.Width, frame.Pixels.Height, frame.Scale, Shadow(4, 15, 0.35, frame.Scale), context =>
        {
            // 先畫完所有的邊再畫底，兩圈才會連成一片。
            DrawArcs(context, frame.Arcs, palette.Edge, width + 2);
            DrawArcs(context, between, palette.Edge, BetweenWidth + 2, PenLineCap.Flat);
            DrawArcs(context, frame.Arcs, palette.Plate, width);
            DrawArcs(context, [.. between.Select(Shorter)], palette.Plate, BetweenWidth, PenLineCap.Flat);
        });
    }

    /// <summary>兩圈正中間的弧，用來補滿兩圈之間的縫。</summary>
    private static FanArc Between(FanArc inner, FanArc outer) => new(inner.Center, (inner.Radius + outer.Radius) / 2,
        Math.Max(inner.StartAngle, outer.StartAngle), Math.Min(inner.EndAngle, outer.EndAngle));

    // 平頭沒有往外多出來的部分，兩端各縮 1 才看得到邊。
    private static FanArc Shorter(FanArc arc) => arc with
    {
        StartAngle = arc.StartAngle + 1 / arc.Radius,
        EndAngle = arc.EndAngle - 1 / arc.Radius,
    };

    private static void DrawArcs(
        DrawingContext context, IReadOnlyList<FanArc> arcs, Color color, double width, PenLineCap cap = PenLineCap.Round)
    {
        foreach (var arc in arcs)
        {
            var (start, end) = (On(arc, arc.StartAngle), On(arc, arc.EndAngle));
            // 只有一個項目時弧長是 0，畫筆不會畫出圓頭。
            if (arc.StartAngle == arc.EndAngle)
            {
                context.DrawEllipse(Brush(color), null, start, width / 2, width / 2);
                continue;
            }
            var path = new StreamGeometry();
            using (var geometry = path.Open())
            {
                geometry.BeginFigure(start, false, false);
                geometry.ArcTo(end, new Size(arc.Radius, arc.Radius), 0, arc.EndAngle - arc.StartAngle > Math.PI,
                    SweepDirection.Clockwise, true, false);
            }
            var pen = new Pen(Brush(color), width) { StartLineCap = cap, EndLineCap = cap };
            context.DrawGeometry(null, pen, path);
        }
    }

    private static Point On(FanArc arc, double angle) => new(
        arc.Center.X + arc.Radius * Math.Sin(angle), arc.Center.Y - arc.Radius * Math.Cos(angle));

    private static SolidColorBrush Brush(Color color) => new(color);

    private static DropShadowEffect Shadow(double depth, double blur, double opacity, double scale) => new()
    {
        Direction = 270,
        ShadowDepth = depth * scale,
        BlurRadius = blur * scale,
        Opacity = opacity,
        Color = Colors.Black,
    };

    private static BitmapSource Render(int width, int height, double scale, Effect? effect, Action<DrawingContext> draw)
    {
        var visual = new DrawingVisual { Effect = effect };
        RenderOptions.SetBitmapScalingMode(visual, BitmapScalingMode.HighQuality);
        using (var context = visual.RenderOpen())
        {
            context.PushTransform(new ScaleTransform(scale, scale));
            draw(context);
            context.Pop();
        }
        var target = new RenderTargetBitmap(width, height, 96, 96, PixelFormats.Pbgra32);
        target.Render(visual);
        target.Freeze();
        return target;
    }
}
