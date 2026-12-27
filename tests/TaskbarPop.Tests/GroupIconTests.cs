using System.Windows.Media;
using System.Windows.Media.Imaging;
using TaskbarPop.Shell;

namespace TaskbarPop.Tests;

public class GroupIconTests
{
    private static readonly Color Plate = Color.FromRgb(0x2C, 0x2C, 0x2C);
    private static readonly Color Edge = Color.FromRgb(0x4A, 0x4A, 0x4A);
    private static readonly Color[] Colours = [Colors.Red, Colors.Lime, Colors.Blue, Colors.Yellow, Colors.Magenta];

    private static List<BitmapSource> Icons(int count) => [.. Colours.Take(count).Select(c => TestImages.Solid(c))];

    private static Color[] Quadrants(BitmapSource image)
    {
        var (near, far) = (image.PixelWidth * 3 / 10, image.PixelWidth * 7 / 10);
        return [TestImages.At(image, near, near), TestImages.At(image, far, near), TestImages.At(image, near, far), TestImages.At(image, far, far)];
    }

    [Fact]
    public void Ico_file_contains_every_size_as_png()
    {
        using var temp = new TempFolder();
        var path = Path.Combine(temp.Path, "icons", "dev.ico");
        GroupIcon.Write(path, Icons(4));

        var bytes = File.ReadAllBytes(path);
        Assert.Equal([0, 0, 1, 0, 8, 0], bytes[..6]);
        for (var i = 0; i < 8; i++)
        {
            var offset = BitConverter.ToInt32(bytes, 6 + 16 * i + 12);
            Assert.Equal([0x89, 0x50, 0x4E, 0x47], bytes[offset..(offset + 4)]);
        }

        using var stream = new MemoryStream(bytes);
        var frames = BitmapDecoder.Create(stream, BitmapCreateOptions.None, BitmapCacheOption.OnLoad).Frames;
        Assert.Equal([16, 20, 24, 32, 40, 48, 64, 256], frames.Select(f => f.PixelWidth).Order());
        Assert.All(frames, f => Assert.Equal(Colours[..4], Quadrants(f)));
        Assert.Equal([path], Directory.GetFiles(Path.GetDirectoryName(path)!));
    }

    [Theory]
    [InlineData(16)]
    [InlineData(32)]
    [InlineData(256)]
    public void Plate_is_dark_with_one_pixel_edge_and_transparent_corners(int size)
    {
        var image = GroupIcon.Render(Icons(4), size);

        Assert.Equal(0, TestImages.At(image, 0, 0).A);
        Assert.Equal(Edge, TestImages.At(image, 0, size / 2));
        Assert.Equal(Edge, TestImages.At(image, size - 1, size / 2));
        Assert.Equal(Plate, TestImages.At(image, 1, size / 2));
        Assert.Equal(Plate, TestImages.At(image, size / 2, size / 2));
    }

    [Fact]
    public void Fewer_than_four_icons_fill_in_order()
    {
        Assert.Equal([Colors.Red, Plate, Plate, Plate], Quadrants(GroupIcon.Render(Icons(1), 64)));
        Assert.Equal([Colors.Red, Colors.Lime, Colors.Blue, Plate], Quadrants(GroupIcon.Render(Icons(3), 64)));
    }

    [Fact]
    public void Only_the_first_four_icons_are_used() =>
        Assert.Equal(Colours[..4], Quadrants(GroupIcon.Render(Icons(5), 64)));
}
