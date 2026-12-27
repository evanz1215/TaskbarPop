using System.IO;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using TaskbarPop.Core;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

public class PlateTests
{
    private static readonly PopPalette Palette = new PopTheme(false, Colors.Blue).Palette;

    private static FanFrame Frame(int count, double scale = 1) => FanFrame.Compute(count, PopAnchor.FromCursor(
        new Point(1280 * scale, 1400 * scale),
        new ScreenInfo(new Rect(0, 0, 2560 * scale, 1440 * scale), new Rect(0, 0, 2560 * scale, 1392 * scale), scale, 8.33)));

    private static Color At(BitmapSource image, FanFrame frame, FanArc arc, double radius, double angle) => TestImages.At(image,
        (int)((arc.Center.X + radius * Math.Sin(angle)) * frame.Scale), (int)((arc.Center.Y - radius * Math.Cos(angle)) * frame.Scale));

    // 陰影效果合成時，顏色可能差 1。
    private static void AssertPlate(Color actual)
    {
        Assert.Equal(255, actual.A);
        Assert.InRange(actual.R, Palette.Plate.R - 1, Palette.Plate.R + 1);
    }

    [Theory]
    [InlineData(1)]
    [InlineData(5)]
    [InlineData(6)]
    [InlineData(7)]
    [InlineData(12)]
    public void Plate_leaves_12_above_and_below_the_icons(int count) => Sta.Run(() =>
    {
        var frame = Frame(count);
        var image = PopRaster.Plate(frame, Palette);
        var (inner, outer) = (frame.Arcs[0], frame.Arcs[^1]);

        // 圖示 32，一半是 16；再加 12 就是底板的邊緣。
        AssertPlate(At(image, frame, outer, outer.Radius + 26, 0));
        Assert.NotEqual(255, At(image, frame, outer, outer.Radius + 31, 0).A);
        AssertPlate(At(image, frame, inner, inner.Radius - 26, 0));
        Assert.NotEqual(255, At(image, frame, inner, inner.Radius - 31, 0).A);
    });

    [Theory]
    [InlineData(1)]
    [InlineData(1.25)]
    [InlineData(1.5)]
    [InlineData(2)]
    public void Two_rings_leave_no_gap_between_them(double scale) => Sta.Run(() =>
    {
        for (var count = 7; count <= 12; count++)
        {
            var frame = Frame(count, scale);
            var image = PopRaster.Plate(frame, Palette);
            var (inner, outer) = (frame.Arcs[0], frame.Arcs[1]);
            var end = Math.Min(inner.EndAngle, outer.EndAngle) - 0.03; // 兩端留給邊線
            // 每圈的底板從中線往外 28，縫在 160 到 178 之間，前後多看一點。
            for (var radius = inner.Radius + 24; radius <= outer.Radius - 24; radius++)
                for (var angle = -end; angle <= end; angle += 0.01)
                    AssertPlate(At(image, frame, inner, radius, angle));
        }
    });
}
