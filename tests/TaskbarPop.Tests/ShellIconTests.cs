using System.Runtime.InteropServices;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using TaskbarPop.Core;
using TaskbarPop.Shell;

namespace TaskbarPop.Tests;

public class ShellIconTests
{
    private static readonly string Explorer = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.Windows), "explorer.exe");

    [Fact]
    public void Exe_icon_has_requested_size_and_transparent_corner() => Sta.Run(() =>
    {
        var icon = ShellIcon.Load(new PopItem("檔案總管", null, Explorer), 128);

        Assert.Equal((128, 128), (icon.PixelWidth, icon.PixelHeight));
        Assert.Equal(PixelFormats.Bgra32, icon.Format);
        Assert.True(icon.IsFrozen);
        Assert.Equal(0, TestImages.At(icon, 0, 0).A);
        Assert.Equal(255, TestImages.At(icon, 64, 64).A);
        Assert.NotEqual(TestImages.Pixels(ShellIcon.Generic(128)), TestImages.Pixels(icon));
    });

    [Fact]
    public void App_id_and_forward_slash_path_give_real_icons() => Sta.Run(() =>
    {
        var generic = TestImages.Pixels(ShellIcon.Generic());

        Assert.NotEqual(generic, TestImages.Pixels(ShellIcon.Load(new PopItem("檔案總管", "Microsoft.Windows.Explorer", null))));
        Assert.Equal(
            TestImages.Pixels(ShellIcon.Load(new PopItem("檔案總管", null, Explorer))),
            TestImages.Pixels(ShellIcon.Load(new PopItem("檔案總管", null, Explorer.Replace('\\', '/')))));
    });

    [Theory]
    [InlineData("TaskbarPop.Tests.NoSuchApp", null)]
    [InlineData(null, @"C:\taskbarpop-no-such-file.exe")]
    [InlineData(null, "https://example.com/")]
    [InlineData(null, "steam://rungameid/1")]
    [InlineData(null, "bad\0path")]
    public void Missing_items_and_urls_use_the_generic_icon(string? appId, string? path) => Sta.Run(() =>
    {
        var icon = ShellIcon.Load(new PopItem("測試", appId, path));

        Assert.Equal((96, 96), (icon.PixelWidth, icon.PixelHeight));
        Assert.True(icon.IsFrozen);
        Assert.Equal(TestImages.Pixels(ShellIcon.Generic()), TestImages.Pixels(icon));
    });

    [Fact]
    public void Generic_icon_is_a_blue_box_that_is_readable_on_light_plates()
    {
        var icon = ShellIcon.Generic();

        Assert.Equal(0, TestImages.At(icon, 0, 0).A);
        Assert.Equal(Color.FromRgb(0x4A, 0x78, 0xB5), TestImages.At(icon, 14, 48));
        Assert.Equal(Colors.White, TestImages.At(icon, 48, 41));
        Assert.False(IconTone.IsPale(icon));
    }

    // 預乘弄錯時，半透明邊緣會變亮或變暗。
    [Fact]
    public void Half_transparent_pixels_keep_their_colour() => Sta.Run(() =>
    {
        using var temp = new TempFolder();
        var path = temp.File("half.ico");
        WriteIco(path, TestImages.Solid(Color.FromArgb(128, 100, 60, 20), 256));

        var colour = TestImages.At(ShellIcon.Load(new PopItem("半透明", null, path)), 48, 48);

        Assert.InRange(colour.A, 126, 130);
        Assert.InRange(colour.R, 97, 103);
        Assert.InRange(colour.G, 57, 63);
        Assert.InRange(colour.B, 17, 23);
    });

    internal static void WriteIco(string path, BitmapSource image)
    {
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(image));
        using var png = new MemoryStream();
        encoder.Save(png);
        // 檔頭 6 位元組，加上一筆 16 位元組的 256px、32 位元項目。
        byte[] header = [0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0, .. BitConverter.GetBytes((int)png.Length), .. BitConverter.GetBytes(22)];
        File.WriteAllBytes(path, [.. header, .. png.ToArray()]);
    }

    [Fact]
    public void Loading_icons_releases_bitmap_handles() => Sta.Run(() =>
    {
        var item = new PopItem("檔案總管", null, Explorer);
        ShellIcon.Load(item);
        var before = GetGuiResources(GetCurrentProcess(), 0);
        for (var i = 0; i < 200; i++)
            ShellIcon.Load(item);

        // 同時執行的其他測試也會用到幾個，洩漏時會多 200 個以上。
        Assert.InRange(GetGuiResources(GetCurrentProcess(), 0) - before, -100, 100);
    });

    [DllImport("user32.dll")]
    private static extern int GetGuiResources(nint process, int kind);

    [DllImport("kernel32.dll")]
    private static extern nint GetCurrentProcess();
}
