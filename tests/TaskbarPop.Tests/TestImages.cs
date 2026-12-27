using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace TaskbarPop.Tests;

internal static class TestImages
{
    public static BitmapSource Create(int size, Func<int, int, Color> colorAt)
    {
        var pixels = new byte[size * size * 4];
        for (var y = 0; y < size; y++)
        {
            for (var x = 0; x < size; x++)
            {
                var color = colorAt(x, y);
                var i = (y * size + x) * 4;
                (pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]) = (color.B, color.G, color.R, color.A);
            }
        }
        var image = BitmapSource.Create(size, size, 96, 96, PixelFormats.Bgra32, null, pixels, size * 4);
        image.Freeze();
        return image;
    }

    public static BitmapSource Solid(Color color, int size = 96) => Create(size, (_, _) => color);

    public static byte[] Pixels(BitmapSource image)
    {
        var straight = new FormatConvertedBitmap(image, PixelFormats.Bgra32, null, 0);
        var pixels = new byte[straight.PixelWidth * straight.PixelHeight * 4];
        straight.CopyPixels(pixels, straight.PixelWidth * 4, 0);
        return pixels;
    }

    public static Color At(BitmapSource image, int x, int y)
    {
        var pixels = Pixels(image);
        var i = (y * image.PixelWidth + x) * 4;
        return Color.FromArgb(pixels[i + 3], pixels[i + 2], pixels[i + 1], pixels[i]);
    }
}
