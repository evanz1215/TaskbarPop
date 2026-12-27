using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace TaskbarPop.Tests;

/// <summary>TaskbarPop 自己的圖示（scripts/make-icon.ps1 畫的）。</summary>
public class AppIconTests
{
    private static readonly Color Blue = Color.FromRgb(0x0F, 0x6C, 0xBD);

    private static string IcoPath([CallerFilePath] string here = "") =>
        Path.Combine(Path.GetDirectoryName(here)!, "..", "..", "src", "TaskbarPop", "TaskbarPop.ico");

    [Fact]
    public void Ico_file_contains_every_size()
    {
        Assert.Equal([16, 20, 24, 32, 40, 48, 64, 256], Frames().Select(f => f.PixelWidth).Order());
        Assert.Equal([16, 20, 24, 32, 40, 48, 64, 256], Frames().Select(f => f.PixelHeight).Order());
    }

    [Theory]
    [InlineData(16)]
    [InlineData(20)]
    [InlineData(24)]
    [InlineData(32)]
    [InlineData(40)]
    [InlineData(48)]
    [InlineData(64)]
    [InlineData(256)]
    public void Ico_and_exe_show_three_white_dots_and_a_line_on_blue(int size)
    {
        AssertLook(Frames().Single(f => f.PixelWidth == size), size);
        AssertLook(FromExe(size), size);
    }

    /// <summary>取樣點用 docs/spec.md「程式圖示」的 32×32 座標，每個尺寸換算到對應的像素。</summary>
    private static void AssertLook(BitmapSource image, int size)
    {
        Color At(double x, double y) => TestImages.At(image, (int)(x * size / 32), (int)(y * size / 32));
        void AssertAll(Color expected, params (double X, double Y)[] points) =>
            Assert.Equal(points.Select(p => (p, expected)), points.Select(p => (p, At(p.X, p.Y))));

        Assert.Equal((size, size), (image.PixelWidth, image.PixelHeight));
        // 底板外圍留一圈透明。
        Assert.Equal([0, 0, 0, 0, 0], new int[] { At(0, 0).A, At(16, 0).A, At(0, 16).A, At(31.9, 16).A, At(16, 31.9).A });
        // 三個點的圓心，橫線的中央與兩端內側。
        AssertAll(Colors.White, (7.5, 15), (16, 9.5), (24.5, 15), (16, 23.5), (12.5, 23.5), (19.5, 23.5));
        // 中央偏下（上面的點和橫線之間）、左邊的點外側、橫線的兩端外側與上下。
        AssertAll(Blue, (16, 18.5), (3, 15), (7.5, 23.5), (24.5, 23.5), (16, 20.5), (16, 26.5));

        // 小尺寸的邊緣會對齊像素，貼近圖案邊緣的點只在 32 以上檢查。
        if (size >= 32)
        {
            AssertAll(Colors.White, (17, 9), (9, 15), (23, 15), (10.5, 23.5), (21, 23.5));
            AssertAll(Blue, (16, 13), (6, 23), (7, 19), (25, 19), (11.5, 13));
        }
    }

    private static IReadOnlyList<BitmapFrame> Frames()
    {
        using var stream = File.OpenRead(IcoPath());
        return BitmapDecoder.Create(stream, BitmapCreateOptions.None, BitmapCacheOption.OnLoad).Frames;
    }

    private static BitmapSource FromExe(int size)
    {
        var exe = Path.Combine(AppContext.BaseDirectory, "TaskbarPop.exe");
        var icons = new nint[1];
        Assert.Equal(1u, PrivateExtractIcons(exe, 0, size, size, icons, null, 1, 0));
        try
        {
            return Imaging.CreateBitmapSourceFromHIcon(icons[0], Int32Rect.Empty, BitmapSizeOptions.FromEmptyOptions());
        }
        finally
        {
            DestroyIcon(icons[0]);
        }
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "PrivateExtractIconsW")]
    private static extern uint PrivateExtractIcons(
        string file, int index, int width, int height, [Out] nint[] icons, [Out] uint[]? ids, uint count, uint flags);

    [DllImport("user32.dll")]
    private static extern bool DestroyIcon(nint icon);
}
