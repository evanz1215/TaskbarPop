using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace TaskbarPop.Shell;

internal static class IconTone
{
    private const int Side = 24;

    /// <summary>看得見的部分幾乎都是白色或很淺的顏色，放在淺色底板上會看不清楚。</summary>
    public static bool IsPale(BitmapSource icon)
    {
        var small = Raster.Render(Side, context => context.DrawImage(icon, new Rect(0, 0, Side, Side)));
        // 轉成未預乘，半透明像素的亮度才不會被透明度拉低。
        var straight = new FormatConvertedBitmap(small, PixelFormats.Bgra32, null, 0);
        var pixels = new byte[Side * Side * 4];
        straight.CopyPixels(pixels, Side * 4, 0);

        var visible = 0;
        var dark = 0;
        for (var i = 0; i < pixels.Length; i += 4)
        {
            if (pixels[i + 3] <= 60)
                continue;
            visible++;
            if (0.114 * pixels[i] + 0.587 * pixels[i + 1] + 0.299 * pixels[i + 2] < 190)
                dark++;
        }
        return visible > 0 && (double)dark / visible < 0.04;
    }
}
