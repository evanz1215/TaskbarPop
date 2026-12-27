using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using TaskbarPop.Settings;

namespace TaskbarPop.Tests;

public class IconImageTests
{
    private static readonly Color Plate = Color.FromRgb(0x2C, 0x2C, 0x2C);

    // 中間是白色、外圈透明的圖示，畫在 24×24，四周各留 9。
    private static BitmapSource Draw(Color text, bool pale)
    {
        var icon = TestImages.Create(48, (x, y) => x is >= 12 and < 36 && y is >= 12 and < 36 ? Colors.White : Colors.Transparent);
        var image = new IconImage { Source = icon, IsPale = pale, Width = 24, Height = 24, Margin = new Thickness(9) };
        image.Resources["TextFillColorPrimaryBrush"] = new SolidColorBrush(text);
        image.Measure(new Size(42, 42));
        // 底比圖示大，但是不能佔用更多位置。
        Assert.Equal(new Size(42, 42), image.DesiredSize);
        image.Arrange(new Rect(0, 0, 42, 42));
        var drawn = new RenderTargetBitmap(42, 42, 96, 96, PixelFormats.Pbgra32);
        drawn.Render(image);
        return drawn;
    }

    [Fact]
    public void Pale_icon_gets_a_dark_rounded_plate_in_light_mode() => Sta.Run(() =>
    {
        var drawn = Draw(Color.FromArgb(0xE4, 0, 0, 0), pale: true);

        Assert.Equal(Colors.White, TestImages.At(drawn, 21, 21));
        Assert.Equal(Plate, TestImages.At(drawn, 11, 21));
        Assert.Equal(Plate, TestImages.At(drawn, 7, 21));
        Assert.Equal(0, TestImages.At(drawn, 6, 6).A);
        Assert.Equal(0, TestImages.At(drawn, 4, 21).A);
    });

    [Theory]
    [InlineData(255, true)]
    [InlineData(0, false)]
    public void Dark_mode_and_other_icons_have_no_plate(byte text, bool pale) => Sta.Run(() =>
    {
        var drawn = Draw(Color.FromRgb(text, text, text), pale);

        Assert.Equal(Colors.White, TestImages.At(drawn, 21, 21));
        Assert.Equal(0, TestImages.At(drawn, 11, 21).A);
        Assert.Equal(0, TestImages.At(drawn, 7, 21).A);
    });
}
