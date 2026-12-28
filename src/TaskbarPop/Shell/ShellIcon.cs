using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using TaskbarPop.Core;

namespace TaskbarPop.Shell;

internal static class ShellIcon
{
    public const int DefaultSize = 96;

    private const int IconOnly = 0x4;

    /// <summary>取得項目的圖示（已 Freeze），有自訂的就用自訂的；取不到時回通用圖示，不丟例外。</summary>
    public static BitmapSource Load(PopItem item, int size = DefaultSize)
    {
        if (CustomIcons.Load(item.Icon, size) is { } custom)
            return custom;
        if (ShellTarget.IsUrl(item))
            return Generic(size);
        try
        {
            return LoadFromShell(ShellTarget.For(item), size);
        }
        // Shell 的 HRESULT 會被轉成各種例外型別，無法逐一列出。
        catch (Exception)
        {
            return Generic(size);
        }
    }

    /// <summary>內建的通用圖示：藍底圓角方框，中間是一個視窗外框。</summary>
    public static BitmapSource Generic(int size = DefaultSize)
    {
        var line = new Pen(Brushes.White, 6);
        return Raster.Render(size, context =>
        {
            context.PushTransform(new ScaleTransform(size / 96.0, size / 96.0));
            context.DrawRoundedRectangle(new SolidColorBrush(Color.FromRgb(0x4A, 0x78, 0xB5)), null, new Rect(6, 6, 84, 84), 18, 18);
            context.DrawRoundedRectangle(null, line, new Rect(26, 28, 44, 40), 5, 5);
            context.DrawLine(line, new Point(26, 41), new Point(70, 41));
            context.Pop();
        });
    }

    /// <summary>取不到時丟例外，種類無法逐一列出。</summary>
    internal static BitmapSource LoadFromShell(string parsingName, int size)
    {
        var interfaceId = typeof(IShellItemImageFactory).GUID;
        SHCreateItemFromParsingName(parsingName, 0, ref interfaceId, out var factory);
        try
        {
            factory.GetImage(new NativeSize { Width = size, Height = size }, IconOnly, out var bitmap);
            try
            {
                // Shell 給的是未預乘的透明圖，這個方法也當成未預乘，半透明邊緣才會正確。
                var source = Imaging.CreateBitmapSourceFromHBitmap(bitmap, 0, Int32Rect.Empty, BitmapSizeOptions.FromEmptyOptions());
                source.Freeze();
                return source;
            }
            finally
            {
                DeleteObject(bitmap);
            }
        }
        finally
        {
            Marshal.ReleaseComObject(factory);
        }
    }

    [ComImport, Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IShellItemImageFactory
    {
        void GetImage(NativeSize size, int flags, out nint bitmap);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeSize
    {
        public int Width;
        public int Height;
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    private static extern void SHCreateItemFromParsingName(string name, nint bindContext, ref Guid interfaceId, out IShellItemImageFactory item);

    [DllImport("gdi32.dll")]
    private static extern bool DeleteObject(nint handle);
}
