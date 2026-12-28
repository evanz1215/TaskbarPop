using System.Runtime.InteropServices;
using TaskbarPop.Host;
using TaskbarPop.Settings;
using TaskbarPop.UI;

namespace TaskbarPop.Shell;

/// <summary>
/// Windows 10 沒有讓桌面程式請求釘選的公開方法，改用檔案總管自己的元件，不會跳出確認。
/// 介面的宣告照 Chromium 的 chrome/installer/util/taskbar_util.cc。不是正式的 API，失敗時使用者還是可以自己從捷徑釘選。
/// </summary>
/// <param name="startMenu">放群組捷徑的開始功能表資料夾；null 時不能釘選。</param>
/// <param name="pinnedFolder">Windows 放已釘選捷徑的資料夾。</param>
internal sealed class Windows10Pin(string? startMenu, string pinnedFolder) : ITaskbarPin
{
    private const int ExplorerCaller = 4;
    private static readonly TimeSpan CheckInterval = TimeSpan.FromMilliseconds(200);

    // 檔案總管的元件要在 STA 使用；它沒有回應時不能卡住畫面。
    private readonly Lazy<StaThread> _thread = new(() => new StaThread("TaskbarPop 釘選"));
    private readonly Lazy<bool> _isSupported = new(CheckSupport);
    private string _appId = "";

    /// <summary>Windows 11 有正式的方法，不用這一個。</summary>
    public static bool IsNeeded => IsNeededOn(Environment.OSVersion.Version);

    internal static bool IsNeededOn(Version windows) => windows is { Major: 10, Build: < 22000 };

    public static string PinnedFolder => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
        @"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");

    public bool IsSupported => _isSupported.Value;

    public bool IsAllowed => true;

    public bool IsDirect => true;

    // 釘選的是捷徑，和程序的識別碼無關，只要記得是哪一組。
    public void UseAppId(string appId) => _appId = appId;

    public Task<bool> RequestAsync()
    {
        var appId = _appId;
        return _thread.Value.Run(() =>
        {
            if (ShortcutWriter.Find(pinnedFolder, appId) is not null)
                return true;
            var shortcut = startMenu is null ? null : ShortcutWriter.Find(startMenu, appId);
            return shortcut is not null && Modify(shortcut, pin: true);
        });
    }

    public Task<bool> UnpinAsync(string appId) => _thread.Value.Run(() =>
    {
        // 檔案總管正在改檔案時可能讀不到，看起來像沒有釘選，所以隔一下再看一次。
        if ((ShortcutWriter.Find(pinnedFolder, appId) ?? FindAgain(appId)) is not { } shortcut)
            return true;
        Modify(shortcut, pin: false);
        // 真的從資料夾消失才算成功。
        for (var i = 0; i < 15; i++)
        {
            if (!File.Exists(shortcut))
                return true;
            Thread.Sleep(CheckInterval);
        }
        return false;
    });

    private string? FindAgain(string appId)
    {
        Thread.Sleep(CheckInterval);
        return ShortcutWriter.Find(pinnedFolder, appId);
    }

    /// <summary>Windows 10 會為每個釘選的項目留一份捷徑，取消時刪掉，所以直接看資料夾。</summary>
    public Task<PinState> PinStateAsync(string groupId) => Task.Run(() =>
    {
        try
        {
            return ShortcutWriter.Exists(pinnedFolder, groupId) ? PinState.Pinned : PinState.NotPinned;
        }
        // 讀到一半時檔案總管可能正在改。
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return PinState.Unknown;
        }
    });

    private static bool CheckSupport()
    {
        try
        {
            Marshal.FinalReleaseComObject(Create());
            return true;
        }
        // 沒有這個類別或介面時，HRESULT 會被轉成各種例外型別。
        catch (Exception ex)
        {
            ErrorLog.Write(ex);
            return false;
        }
    }

    private static IPinnedList3 Create() => (IPinnedList3)new TaskbandPin();

    private static bool Modify(string shortcut, bool pin)
    {
        var item = ILCreateFromPath(shortcut);
        if (item == 0)
            throw new FileNotFoundException(null, shortcut);
        try
        {
            var list = Create();
            try
            {
                Marshal.ThrowExceptionForHR(list.Modify(pin ? 0 : item, pin ? item : 0, ExplorerCaller));
                return true;
            }
            finally
            {
                Marshal.FinalReleaseComObject(list);
            }
        }
        finally
        {
            ILFree(item);
        }
    }

    [ComImport, Guid("90AA3A4E-1CBA-4233-B8BB-535773D48449")]
    private class TaskbandPin;

    // 只用到 Modify，前面的方法只是占位置，不能呼叫，順序也不能改。
    [ComImport, Guid("0DD79AE2-D156-45D4-9EEB-3B549769E940"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IPinnedList3
    {
        void EnumObjects();
        void GetPinnableInfo();
        void IsPinnable();
        void Resolve();
        void LegacyModify();
        void GetChangeCount();
        void IsPinned();
        void GetPinnedItem();
        void GetAppIDForPinnedItem();
        void ItemChangeNotify();
        void UpdateForRemovedItemsAsNecessary();
        void PinShellLink();
        void GetPinnedItemForAppID();
        [PreserveSig]
        int Modify(nint unpin, nint pin, int caller);
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, EntryPoint = "ILCreateFromPathW")]
    private static extern nint ILCreateFromPath(string path);

    [DllImport("shell32.dll")]
    private static extern void ILFree(nint idList);
}
