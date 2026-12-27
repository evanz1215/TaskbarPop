using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace TaskbarPop.Shell;

/// <summary>群組圖示：深色圓角底加上前四個 App 的 2×2 圖示。</summary>
internal static class GroupIcon
{
    /// <summary>來源圖示的建議大小：256px 圖示裡每一格約 100px。</summary>
    public const int SourceSize = 128;

    public static readonly IReadOnlyList<int> Sizes = [256, 64, 48, 40, 32, 24, 20, 16];

    private static readonly Color Plate = Color.FromRgb(0x2C, 0x2C, 0x2C);
    private static readonly Color Edge = Color.FromRgb(0x4A, 0x4A, 0x4A);

    public static void Write(string path, IReadOnlyList<BitmapSource> icons)
    {
        var images = Sizes.Select(size => EncodePng(Render(icons, size))).ToList();
        Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(path))!);
        var temp = $"{path}.{Guid.NewGuid():N}.tmp";
        try
        {
            using (var writer = new BinaryWriter(File.Create(temp)))
                WriteIco(writer, images);
            File.Move(temp, path, overwrite: true);
        }
        finally
        {
            File.Delete(temp);
        }
    }

    public static BitmapSource Render(IReadOnlyList<BitmapSource> icons, int size)
    {
        // 格子對齊整數像素，小尺寸才不會糊；剩餘寬度是奇數時加寬中間的縫，讓左右留白相同。
        var padding = Math.Max(2, (int)Math.Round(size * 2.5 / 28));
        var gap = Math.Max(1, (int)Math.Round(size / 28.0));
        if ((size - 2 * padding - gap) % 2 != 0)
            gap++;
        var cell = (size - 2 * padding - gap) / 2;
        var radius = size * 6 / 28.0;

        return Raster.Render(size, context =>
        {
            context.DrawRoundedRectangle(new SolidColorBrush(Plate), new Pen(new SolidColorBrush(Edge), 1),
                new Rect(0.5, 0.5, size - 1, size - 1), radius, radius);
            for (var i = 0; i < Math.Min(4, icons.Count); i++)
            {
                var x = padding + i % 2 * (cell + gap);
                var y = padding + i / 2 * (cell + gap);
                context.DrawImage(icons[i], new Rect(x, y, cell, cell));
            }
        });
    }

    private static byte[] EncodePng(BitmapSource image)
    {
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(image));
        using var stream = new MemoryStream();
        encoder.Save(stream);
        return stream.ToArray();
    }

    private static void WriteIco(BinaryWriter writer, List<byte[]> images)
    {
        writer.Write((ushort)0);
        writer.Write((ushort)1);
        writer.Write((ushort)images.Count);
        var offset = 6 + 16 * images.Count;
        for (var i = 0; i < images.Count; i++)
        {
            var side = (byte)(Sizes[i] % 256); // 格式規定 256 寫成 0
            writer.Write(side);
            writer.Write(side);
            writer.Write((ushort)0);
            writer.Write((ushort)1);
            writer.Write((ushort)32);
            writer.Write(images[i].Length);
            writer.Write(offset);
            offset += images[i].Length;
        }
        foreach (var image in images)
            writer.Write(image);
    }
}
