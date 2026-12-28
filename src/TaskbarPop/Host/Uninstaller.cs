using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using TaskbarPop.Core;
using TaskbarPop.Shell;
using TaskbarPop.Update;

namespace TaskbarPop.Host;

/// <summary>解除安裝前清掉 TaskbarPop 自己產生的東西。群組、設定、備份、自訂的圖片與使用者放進來的檔案都留著，執行檔由安裝工具刪除。</summary>
internal static class Uninstaller
{
    // 和 GroupIcon 畫的底板與邊相同；那邊改了顏色，測試會失敗。舊的顏色要留著，才認得舊版產生的圖示。
    private static readonly Color Plate = Color.FromRgb(0x2C, 0x2C, 0x2C);
    private static readonly Color Edge = Color.FromRgb(0x4A, 0x4A, 0x4A);

    /// <summary>
    /// 要在 STA 執行緒呼叫；不顯示訊息，問題都寫進 error.log。
    /// 回傳程式的結束碼：1 只代表程式結束不了，這時什麼都沒有移除；有東西清不掉時仍然是 0。
    /// </summary>
    /// <param name="exit">請執行中的程式結束，等到真的結束才回來；結束不了時回 false。</param>
    public static int Run(Func<bool> exit) => Run(exit, Environment.ProcessPath!, AppPaths.ShortcutsFolder, AppPaths.IconsFolder,
        UpdateFiles.ForCurrentUser(), AppPaths.StartMenuFolder, AppPaths.DesktopFolder, AutoStart.CanChange ? AutoStart.ForCurrentUser() : null, ErrorLog.Write);

    /// <param name="exit">在移除任何東西之前呼叫，否則執行中的程式可能又產生捷徑。</param>
    /// <param name="exePath">要解除安裝的執行檔，指向別的位置的捷徑與啟動項目都不動。</param>
    /// <param name="startMenu">null 時不碰開始功能表。</param>
    /// <param name="autoStart">null 時不碰開機自動啟動。</param>
    internal static int Run(
        Func<bool> exit, string exePath, string shortcuts, string icons, UpdateFiles updates, string? startMenu, string desktop,
        AutoStart? autoStart, Action<Exception> log)
    {
        try
        {
            if (!exit())
                throw new TimeoutException("TaskbarPop 沒有結束，所以什麼都沒有移除。");
        }
        // 問不到程式有沒有在執行，也當成結束不了。
        catch (Exception ex)
        {
            log(ex);
            return 1;
        }

        Action[] steps =
        [
            () => autoStart?.RemoveOwn(),
            () => ShortcutWriter.RemoveOwn(shortcuts, exePath, log),
            () => { if (startMenu is not null) ShortcutWriter.RemoveOwn(startMenu, exePath, log); },
            () => ShortcutWriter.RemoveFromDesktop(desktop, exePath),
            () => RemoveIcons(icons, log),
            () => RemoveUpdates(updates, log),
        ];
        foreach (var step in steps)
            Try(step, log);
        return 0;
    }

    /// <summary>其中一樣清不掉時，其他的照樣要清。</summary>
    private static void Try(Action step, Action<Exception> log)
    {
        try
        {
            step();
        }
        catch (Exception ex)
        {
            log(ex);
        }
    }

    private static void RemoveIcons(string folder, Action<Exception> log)
    {
        if (!Directory.Exists(folder))
            return;
        foreach (var path in Directory.GetFiles(folder, "*.ico"))
        {
            Try(() =>
            {
                if (IsGroupIcon(path))
                    File.Delete(path);
            }, log);
        }
        RemoveIfEmpty(folder);
    }

    private static void RemoveUpdates(UpdateFiles updates, Action<Exception> log)
    {
        if (!Directory.Exists(updates.Folder))
            return;
        foreach (var path in updates.Own())
            Try(() => File.Delete(path), log);
        RemoveIfEmpty(updates.Folder);
    }

    private static void RemoveIfEmpty(string folder)
    {
        if (!Directory.EnumerateFileSystemEntries(folder).Any())
            Directory.Delete(folder);
    }

    /// <summary>
    /// 內容是 GroupIcon 產生的：最後面有它的記號；舊版的沒有記號，要尺寸相同，而且最大的那一張有深色底板和它的邊。
    /// 看檔名分不出來：刪掉的群組會留下圖示，使用者也可能放了自己的 .ico。只看尺寸也不夠，很多圖示都是這幾種。
    /// </summary>
    private static bool IsGroupIcon(string path)
    {
        try
        {
            var content = File.ReadAllBytes(path);
            if (GroupIcon.IsMarked(content))
                return true;
            using var stream = new MemoryStream(content);
            var frames = BitmapDecoder.Create(stream, BitmapCreateOptions.PreservePixelFormat, BitmapCacheOption.OnLoad).Frames;
            if (!frames.Select(f => f.PixelWidth).Order().SequenceEqual(GroupIcon.Sizes.Order()))
                return false;
            var largest = new FormatConvertedBitmap(frames.MaxBy(f => f.PixelWidth)!, PixelFormats.Bgra32, null, 0);
            // 上緣中間：第一格是邊，往下兩格是底板，四個 App 的圖示都碰不到這裡。
            return ColorAt(largest, 0) == Edge && ColorAt(largest, 2) == Plate;
        }
        // 不是圖示，或是壞掉的檔案：一律當成使用者的。
        catch (Exception ex) when (ex is NotSupportedException or FileFormatException or COMException or ArgumentException or OverflowException)
        {
            return false;
        }
    }

    private static Color ColorAt(BitmapSource image, int y)
    {
        var pixel = new byte[4];
        image.CopyPixels(new Int32Rect(image.PixelWidth / 2, y, 1, 1), pixel, 4, 0);
        return Color.FromArgb(pixel[3], pixel[2], pixel[1], pixel[0]);
    }
}
