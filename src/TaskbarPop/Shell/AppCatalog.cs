using System.Runtime.InteropServices;
using TaskbarPop.Core;

namespace TaskbarPop.Shell;

internal static class AppCatalog
{
    private const int AssociationsChanged = 0x08000000;
    private const uint DisplayName = 0;
    private const uint ParsingName = 0x80018001; // SIGDN_PARENTRELATIVEPARSING，也就是 appId

    private static readonly Guid EnumItems = new("94f60519-2850-4924-aa5a-d15e84868039"); // BHID_EnumItems

    // 開始功能表裡的說明文件與網址，不是 App。
    private static readonly string[] DocumentExtensions = [".chm", ".txt", ".htm", ".html", ".url", ".pdf"];

    /// <summary>
    /// 列出已安裝的 App，依名稱排序，和 Get-StartApps 相同但少了說明文件、網址、解除安裝程式與 TaskbarPop 自己。
    /// 請在 STA 執行緒呼叫，約需 0.3 秒；整個清單讀不到時丟例外。
    /// </summary>
    public static IReadOnlyList<PopItem> List()
    {
        var apps = new List<PopItem>();
        var itemId = typeof(IShellItem).GUID;
        SHCreateItemFromParsingName("shell:AppsFolder", 0, ref itemId, out var folder);
        IEnumShellItems? items = null;
        try
        {
            var (handler, listId) = (EnumItems, typeof(IEnumShellItems).GUID);
            folder.BindToHandler(0, ref handler, ref listId, out items);
            while (items.Next(1, out var item, out var count) == 0 && count == 1)
            {
                try
                {
                    var appId = NameOf(item, ParsingName);
                    if (IsApp(appId))
                        apps.Add(new PopItem(NameOf(item, DisplayName), appId, null));
                }
                // 剛好在這時被移除的 App 讀不到名稱，略過它就好。
                catch (COMException)
                {
                }
                finally
                {
                    Marshal.ReleaseComObject(item);
                }
            }
        }
        finally
        {
            if (items is not null)
                Marshal.ReleaseComObject(items);
            Marshal.ReleaseComObject(folder);
        }
        return [.. apps.OrderBy(a => a.Name, StringComparer.CurrentCulture)];
    }

    /// <summary>不是說明文件、網址或解除安裝程式，也不是 TaskbarPop 自己的群組。</summary>
    internal static bool IsApp(string appId)
    {
        const StringComparison ignoreCase = StringComparison.OrdinalIgnoreCase;
        // 釘選過的群組在開始功能表有捷徑，不能出現在自己的清單裡。
        if (appId.StartsWith(ShortcutWriter.AppUserModelIdPrefix, ignoreCase)
            || appId.StartsWith("http://", ignoreCase) || appId.StartsWith("https://", ignoreCase)
            || DocumentExtensions.Any(extension => appId.EndsWith(extension, ignoreCase)))
            return false;
        // uninst 也包含在 unins 裡。只看檔名，資料夾叫什麼都沒關係。
        return !Path.GetFileName(appId).Contains("unins", ignoreCase);
    }

    /// <summary>圖示檔的內容換了但路徑沒變，要通知檔案總管與工作列重新讀取。</summary>
    public static void RefreshIcons() => SHChangeNotify(AssociationsChanged, 0, 0, 0);

    private static string NameOf(IShellItem item, uint kind)
    {
        item.GetDisplayName(kind, out var text);
        try { return Marshal.PtrToStringUni(text)!; }
        finally { Marshal.FreeCoTaskMem(text); }
    }

    // 只用到前面幾個方法，其餘的不必宣告；順序不能改。
    [ComImport, Guid("43826d1e-e718-42ee-bc55-a1e261c37bfe"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IShellItem
    {
        void BindToHandler(nint bindContext, ref Guid handler, ref Guid interfaceId, out IEnumShellItems items);
        void GetParent(out IShellItem parent);
        void GetDisplayName(uint kind, out nint text);
    }

    [ComImport, Guid("70629033-e363-4a28-a567-0db78006e6d7"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IEnumShellItems
    {
        [PreserveSig]
        int Next(uint wanted, out IShellItem item, out uint count);
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    private static extern void SHCreateItemFromParsingName(string name, nint bindContext, ref Guid interfaceId, out IShellItem item);

    [DllImport("shell32.dll")]
    private static extern void SHChangeNotify(int eventId, uint flags, nint item1, nint item2);
}
