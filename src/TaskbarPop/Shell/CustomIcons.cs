using System.Security.Cryptography;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using TaskbarPop.Core;

namespace TaskbarPop.Shell;

/// <summary>使用者自己選的圖示：複製成正方形的 PNG 存在 custom-icons，原本的圖片之後可以移動或刪除。</summary>
internal static class CustomIcons
{
    /// <summary>存檔的大小，和 .ico 最大的那一張相同。</summary>
    public const int Side = 256;

    // JPG 的拍攝方向，手機的照片常常要靠它才會是正的。
    private const string OrientationQuery = "/app1/ifd/{ushort=274}";

    /// <summary>這些檔案用 Windows 顯示的圖示，其他的都當成圖片打開。</summary>
    private static readonly string[] Programs = [".exe", ".lnk", ".url"];

    /// <summary>選檔案的對話框列出的類型。</summary>
    public const string Patterns = "*.png;*.jpg;*.jpeg;*.bmp;*.ico;*.exe;*.lnk;*.url";

    /// <summary>
    /// 複製一份並回傳檔名，要寫進 groups.json。內容相同的圖片只有一份。
    /// 檔案打不開或不是圖片時丟例外，種類無法逐一列出。要在 STA 執行緒呼叫。
    /// </summary>
    public static string Import(string file)
    {
        var picture = Programs.Contains(Path.GetExtension(file), StringComparer.OrdinalIgnoreCase)
            ? ShellIcon.LoadFromShell(Path.GetFullPath(file), Side)
            : Decode(File.ReadAllBytes(file));
        var content = Raster.EncodePng(Fit(picture, Side));
        var name = $"{Convert.ToHexString(SHA256.HashData(content))[..32].ToLowerInvariant()}.png";
        var path = Path.Combine(AppPaths.CustomIconsFolder, name);
        SafeFile.RetryWhileBusy(() =>
        {
            // 已經有的不重寫，背景程式可能正在讀；被改壞的要換掉。
            if (SafeFile.ReadOrNull(path) is not { } existing || !existing.AsSpan().SequenceEqual(content))
                SafeFile.Write(path, content);
            return true;
        });
        return name;
    }

    /// <summary>size×size 的圖示（已 Freeze）；沒有自訂、檔案不見或壞掉時是 null，這時改用原本的圖示。</summary>
    /// <param name="name">groups.json 裡的檔名。</param>
    public static BitmapSource? Load(string? name, int size)
    {
        if (name is null)
            return null;
        try
        {
            return SafeFile.ReadOrNull(Path.Combine(AppPaths.CustomIconsFolder, name)) is { } content
                ? Fit(Decode(content), size)
                : null;
        }
        // 解碼會丟出各種例外，無法逐一列出。
        catch (Exception)
        {
            return null;
        }
    }

    private static BitmapSource Decode(byte[] content)
    {
        using var stream = new MemoryStream(content);
        // .ico 有好幾種大小，用最大的；一樣大時用顏色最多的。
        var frame = BitmapDecoder.Create(stream, BitmapCreateOptions.None, BitmapCacheOption.OnLoad).Frames
            .OrderByDescending(f => f.PixelWidth).ThenByDescending(f => f.Format.BitsPerPixel).First();
        if (Turn(frame) is not { } turn)
            return frame;
        var turned = new TransformedBitmap(frame, turn);
        turned.Freeze();
        return turned;
    }

    private static Transform? Turn(BitmapFrame frame)
    {
        ushort? orientation;
        try { orientation = (frame.Metadata as BitmapMetadata)?.GetQuery(OrientationQuery) as ushort?; }
        // 不是 JPG，或是這張圖片的格式沒有這種資料。
        catch (Exception ex) when (ex is NotSupportedException or InvalidOperationException or ArgumentException or IOException) { return null; }
        // 矩陣先鏡像再轉，和 EXIF 的八種方向對應。
        Matrix? matrix = orientation switch
        {
            2 => new Matrix(-1, 0, 0, 1, 0, 0),
            3 => new Matrix(-1, 0, 0, -1, 0, 0),
            4 => new Matrix(1, 0, 0, -1, 0, 0),
            5 => new Matrix(0, 1, 1, 0, 0, 0),
            6 => new Matrix(0, 1, -1, 0, 0, 0),
            7 => new Matrix(0, -1, -1, 0, 0, 0),
            8 => new Matrix(0, -1, 1, 0, 0, 0),
            _ => null,
        };
        return matrix is { } turn ? new MatrixTransform(turn) : null;
    }

    /// <summary>完整放進正方形的中間，不變形也不裁切，空的地方透明。</summary>
    internal static BitmapSource Fit(BitmapSource image, int size)
    {
        var scale = (double)size / Math.Max(image.PixelWidth, image.PixelHeight);
        var (width, height) = (image.PixelWidth * scale, image.PixelHeight * scale);
        return Raster.Render(size, context => context.DrawImage(image, new Rect((size - width) / 2, (size - height) / 2, width, height)));
    }
}
