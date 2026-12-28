using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace TaskbarPop.Shell;

/// <summary>群組圖示：深色圓角底加上前四個 App 的 2×2 圖示，或是使用者自己選的圖片。</summary>
internal static class GroupIcon
{
    /// <summary>來源圖示的建議大小：256px 圖示裡每一格約 100px。</summary>
    public const int SourceSize = 128;

    public static readonly IReadOnlyList<int> Sizes = [256, 64, 48, 40, 32, 24, 20, 16];

    private static readonly Color Plate = Color.FromRgb(0x2C, 0x2C, 0x2C);
    private static readonly Color Edge = Color.FromRgb(0x4A, 0x4A, 0x4A);

    /// <summary>接在檔案最後面，讀圖示的程式不會看到。自訂的圖片看不出是誰做的，解除安裝時靠它分辨。</summary>
    private static ReadOnlySpan<byte> Mark => "TaskbarPop group icon"u8;

    public static void Write(string path, IReadOnlyList<BitmapSource> icons) => Write(path, size => Render(icons, size));

    /// <summary>用使用者選的圖片，不加底板。</summary>
    public static void WriteCustom(string path, BitmapSource image) => Write(path, size => CustomIcons.Fit(image, size));

    /// <summary>內容是這裡產生的；1.2.0 以前的檔案沒有記號，會回 false。</summary>
    public static bool IsMarked(byte[] content) => content.AsSpan().EndsWith(Mark);

    private static void Write(string path, Func<int, BitmapSource> render)
    {
        var images = Sizes.Select(size => Raster.EncodePng(render(size))).ToList();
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
        writer.Write(Mark);
    }
}
