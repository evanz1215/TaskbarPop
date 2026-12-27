using System.Windows.Media;
using TaskbarPop.Shell;

namespace TaskbarPop.Tests;

public class IconToneTests
{
    private static Color Gray(byte value) => Color.FromRgb(value, value, value);

    [Fact]
    public void White_glyph_on_transparent_background_is_pale() =>
        Assert.True(IconTone.IsPale(TestImages.Create(96, (x, _) => x is > 20 and < 76 ? Colors.White : Colors.Transparent)));

    [Theory]
    [InlineData(191, true)]
    [InlineData(189, false)]
    public void Brightness_limit_is_190(byte value, bool expected) =>
        Assert.Equal(expected, IconTone.IsPale(TestImages.Solid(Gray(value))));

    // 每個通道的權重不同：純綠 150、純紅 76 都低於 190，黃色 226 高於 190。
    [Theory]
    [InlineData(0, 255, 0, false)]
    [InlineData(255, 0, 0, false)]
    [InlineData(255, 255, 0, true)]
    [InlineData(0, 255, 255, false)]
    public void Brightness_is_weighted_by_channel(byte r, byte g, byte b, bool expected) =>
        Assert.Equal(expected, IconTone.IsPale(TestImages.Solid(Color.FromRgb(r, g, b))));

    // 24×24 共 576 像素，4% 是 23.04 個。
    [Theory]
    [InlineData(23, true)]
    [InlineData(24, false)]
    public void Up_to_four_percent_dark_pixels_is_still_pale(int darkPixels, bool expected) =>
        Assert.Equal(expected, IconTone.IsPale(TestImages.Create(24, (x, y) => y * 24 + x < darkPixels ? Colors.Black : Colors.White)));

    [Fact]
    public void Nearly_transparent_dark_pixels_do_not_count()
    {
        Assert.True(IconTone.IsPale(TestImages.Create(24, (x, _) => x < 12 ? Color.FromArgb(60, 0, 0, 0) : Colors.White)));
        Assert.False(IconTone.IsPale(TestImages.Create(24, (x, _) => x < 12 ? Color.FromArgb(61, 0, 0, 0) : Colors.White)));
    }

    [Fact]
    public void Half_transparent_white_is_pale() =>
        Assert.True(IconTone.IsPale(TestImages.Solid(Color.FromArgb(128, 255, 255, 255))));

    [Fact]
    public void Fully_transparent_image_is_not_pale() =>
        Assert.False(IconTone.IsPale(TestImages.Solid(Colors.Transparent)));
}
