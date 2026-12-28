using System.Runtime.InteropServices;
using System.Text;
using TaskbarPop.Core;

namespace TaskbarPop.Shell;

/// <summary>
/// 列出工作列上的視窗，並查出群組裡的項目用什麼認出它的視窗。只讀取，不改變任何視窗，也不讀標題。
/// 用到的是 STA 元件，建立、使用與釋放都要在同一個 STA 執行緒。
/// </summary>
internal sealed class OpenWindows : IDisposable
{
    private const int ExtendedStyle = -20;
    private const long Topmost = 0x8;
    private const long ToolWindow = 0x80;
    private const long AppWindow = 0x40000;
    private const long NoActivate = 0x08000000;
    private const uint Owner = 4;
    private const int Cloaked = 14;
    private const int QueryLimitedInformation = 0x1000;
    private const ushort StringVariant = 31;
    private const int MaxText = 1024;
    private const uint DontVerify = 0x4000;

    private static readonly PropertyKey AppUserModelId = new(new("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), 5);
    private static readonly PropertyKey LinkTarget = new(new("B9B4B3FC-2B51-4A42-B5D8-324146AFCF25"), 2);
    private static readonly PropertyKey LinkArguments = new(new("436F2667-14E2-4FEB-B30A-146C53B5B674"), 100);

    /// <summary>商店 App 的種類：1 是一般的商店 App，2 是包成商店 App 的桌面程式；其他的都不是商店 App。</summary>
    private static readonly PropertyKey HostEnvironment = new(new("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), 14);
    private const uint StoreApp = 1;
    private const uint PackagedDesktopApp = 2;

    private static readonly string[] Programs = [".exe", ".com", ".bat", ".cmd", ".msc"];

    private readonly IApplicationResolver? _resolver;
    private IVirtualDesktopManager? _desktops;

    /// <param name="useTaskbarRules">false 時只用正式的 API，和工作列的判斷方式不能用時相同。</param>
    public OpenWindows(bool useTaskbarRules = true) =>
        _resolver = useTaskbarRules ? Create<IApplicationResolver>(() => new ApplicationResolver()) : null;

    public void Dispose()
    {
        if (_resolver is not null)
            Marshal.ReleaseComObject(_resolver);
        if (_desktops is not null)
            Marshal.ReleaseComObject(_desktops);
    }

    /// <summary>會出現在工作列上的視窗，由前到後。</summary>
    public IReadOnlyList<OpenWindow> List()
    {
        var all = new List<nint>();
        // 例外不能穿過 Windows 的回呼，所以先收集，離開後再逐一查詢。
        EnumWindows((window, _) =>
        {
            all.Add(window);
            return true;
        }, 0);
        return [.. all.Where(window => IsWindowVisible(window) && WindowMatch.IsOnTaskbar(TraitsOf(window))).Select(Describe)];
    }

    /// <summary>項目不存在或讀不到時，查不到的部分是 null，並標示 NotFound；可能只是暫時的。</summary>
    public AppIdentity IdentityOf(PopItem item)
    {
        if (item.AppId is not null)
        {
            var appId = WithRealPath(item.AppId);
            return WithItem(ShellTarget.For(item), shellItem => new AppIdentity(
                appId, TextOf(shellItem, LinkTarget), HasArguments: TextOf(shellItem, LinkArguments) is not null))
                ?? new AppIdentity(appId, null, NotFound: true);
        }

        string path;
        try
        {
            path = ShellTarget.For(item);
        }
        // 路徑含空字元或太長，再查也不會有結果；不能讓它影響同一次查詢的其他項目。
        catch (Exception ex) when (ex is ArgumentException or PathTooLongException)
        {
            return AppIdentity.None;
        }
        if (ShellTarget.IsUrl(item) || Directory.Exists(path))
            return AppIdentity.None;
        if (IsExe(path))
            return new AppIdentity(null, path, IsPath: true);
        return IsShortcut(path) ? IdentityOfShortcut(path) : AppIdentity.None;
    }

    /// <summary>
    /// 能不能用系統管理員身分啟動，和開始功能表有沒有「以系統管理員身分執行」相同。
    /// 不問右鍵選單本身：那會載入別的程式的外掛，又慢又可能出錯。不丟例外；要在 STA 執行緒呼叫。
    /// </summary>
    public static bool CanRunAsAdmin(PopItem item)
    {
        string name;
        try
        {
            name = ShellTarget.For(item);
        }
        catch (Exception ex) when (ex is ArgumentException or PathTooLongException)
        {
            return false;
        }
        if (item.AppId is null && !IsShortcut(name))
            return !ShellTarget.IsUrl(item) && IsProgram(name) && !Directory.Exists(name);
        return WithItem(name, found => new AppKind(NumberOf(found, HostEnvironment), TextOf(found, LinkTarget))) switch
        {
            null or { Host: StoreApp } => false,
            { Host: PackagedDesktopApp } => true,
            var app => IsProgram(app.Target),
        };
    }

    // 捷徑的目標也可能是網址，https://example.com 的結尾看起來就像 .com 程式。
    private static bool IsProgram(string? path) =>
        !(Uri.TryCreate(path, UriKind.Absolute, out var uri) && !uri.IsFile) &&
        Programs.Contains(Path.GetExtension(path), StringComparer.OrdinalIgnoreCase);

    private static bool IsShortcut(string path) => Path.GetExtension(path).Equals(".lnk", StringComparison.OrdinalIgnoreCase);

    internal WindowTraits TraitsOf(nint window)
    {
        var style = (long)GetWindowLongPtr(window, ExtendedStyle);
        var cloak = DwmGetWindowAttribute(window, Cloaked, out var value, sizeof(int)) == 0 ? value : 0;
        return new WindowTraits
        {
            IsVisible = IsWindowVisible(window),
            IsForced = (style & AppWindow) != 0,
            IsTool = (style & ToolWindow) != 0,
            IsNoActivate = (style & NoActivate) != 0,
            HasOwner = GetWindow(window, Owner) != 0,
            Cloak = cloak,
            HasDesktop = cloak == WindowMatch.CloakedByShell && HasDesktop(window),
        };
    }

    internal OpenWindow Describe(nint window)
    {
        var (exe, packageId) = ProcessOf(window);
        string? id = null;
        if (_resolver?.GetAppIDForWindow(window, out id, out _, out _, out _) != 0 || string.IsNullOrEmpty(id))
            id = OwnId(window) ?? packageId;
        return new OpenWindow(window, WithRealPath(id), exe, ((long)GetWindowLongPtr(window, ExtendedStyle) & Topmost) != 0, IsIconic(window));
    }

    private AppIdentity IdentityOfShortcut(string path)
    {
        ShortcutInfo info;
        try
        {
            info = ShortcutWriter.Read(path);
        }
        // 檔案不見了、內容壞掉或網路連不上時會丟出各種例外，都先當作沒開。
        catch (Exception)
        {
            return AppIdentity.None with { NotFound = true };
        }
        var target = Environment.ExpandEnvironmentVariables(info.Target);
        if (!IsExe(target))
            return AppIdentity.None;
        var id = WithItem(path, item => _resolver?.GetAppIDForShortcut(item, out var found) == 0 ? found : null);
        return new AppIdentity(WithRealPath(id ?? info.AppUserModelId), target, !string.IsNullOrWhiteSpace(info.Arguments), IsPath: true);
    }

    /// <summary>
    /// 識別碼是路徑時，Windows 會把 Program Files 這類資料夾寫成 {GUID}，換成實際路徑才能和啟動目標比對。
    /// 不是這種寫法，或不認得的 GUID，原樣傳回。
    /// </summary>
    internal static string? WithRealPath(string? id)
    {
        var end = id?.IndexOf('\\') ?? -1;
        if (end < 0 || !Guid.TryParseExact(id![..end], "B", out var folder))
            return id;
        return SHGetKnownFolderPath(ref folder, DontVerify, 0, out var path) == 0 ? path + id[end..] : id;
    }

    private static bool IsExe(string path) => Path.GetExtension(path).Equals(".exe", StringComparison.OrdinalIgnoreCase);

    private bool HasDesktop(nint window)
    {
        _desktops ??= Create<IVirtualDesktopManager>(() => new VirtualDesktopManager());
        return _desktops?.GetWindowDesktopId(window, out var desktop) == 0 && desktop != Guid.Empty;
    }

    /// <summary>執行檔與套件的識別碼，查不到的是 null。</summary>
    private static (string? Exe, string? PackageId) ProcessOf(nint window)
    {
        GetWindowThreadProcessId(window, out var id);
        var process = OpenProcess(QueryLimitedInformation, false, id);
        if (process == 0)
            return (null, null);
        try
        {
            var size = MaxText;
            var exe = new StringBuilder(size);
            var hasExe = QueryFullProcessImageName(process, 0, exe, ref size);
            size = MaxText;
            var packageId = new StringBuilder(size);
            var hasPackage = GetApplicationUserModelId(process, ref size, packageId) == 0;
            return (hasExe ? exe.ToString() : null, hasPackage ? packageId.ToString() : null);
        }
        finally
        {
            CloseHandle(process);
        }
    }

    /// <summary>App 替視窗設定的識別碼，沒有設定時是 null。</summary>
    private static string? OwnId(nint window)
    {
        var storeId = typeof(IPropertyStore).GUID;
        if (SHGetPropertyStoreForWindow(window, ref storeId, out var store) != 0)
            return null;
        try
        {
            var key = AppUserModelId;
            if (store.GetValue(ref key, out var value) != 0)
                return null;
            try { return value.Type == StringVariant ? Marshal.PtrToStringUni(value.Pointer) : null; }
            finally { PropVariantClear(ref value); }
        }
        finally
        {
            Marshal.ReleaseComObject(store);
        }
    }

    private static string? TextOf(IShellItem2 item, PropertyKey key) =>
        item.GetString(ref key, out var text) == 0 && !string.IsNullOrWhiteSpace(text) ? text : null;

    private static uint NumberOf(IShellItem2 item, PropertyKey key) => item.GetUInt32(ref key, out var number) == 0 ? number : 0;

    /// <summary>Shell 找不到這個名稱時回 null。</summary>
    private static T? WithItem<T>(string name, Func<IShellItem2, T?> read) where T : class
    {
        var itemId = typeof(IShellItem2).GUID;
        if (SHCreateItemFromParsingName(name, 0, ref itemId, out var item) != 0)
            return null;
        try { return read(item); }
        finally { Marshal.ReleaseComObject(item); }
    }

    /// <summary>這個版本的 Windows 沒有這個元件或介面時回 null。</summary>
    private static T? Create<T>(Func<object> create) where T : class
    {
        try { return (T)create(); }
        catch (Exception ex) when (ex is COMException or InvalidCastException) { return null; }
    }

    private sealed record AppKind(uint Host, string? Target);

    private delegate bool WindowCallback(nint window, nint parameter);

    [StructLayout(LayoutKind.Sequential, Pack = 4)]
    private readonly struct PropertyKey(Guid formatId, uint propertyId)
    {
        public readonly Guid FormatId = formatId;
        public readonly uint PropertyId = propertyId;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PropVariant
    {
        public ushort Type;
        public ushort Reserved1;
        public ushort Reserved2;
        public ushort Reserved3;
        public nint Pointer;
        public nint Extra;
    }

    [ComImport, Guid("660B90C8-73A9-4B58-8CAE-355B7F55341B")]
    private class ApplicationResolver;

    /// <summary>工作列自己用來分組的元件。不是正式的 API，以後的 Windows 可能沒有。</summary>
    [ComImport, Guid("DE25675A-72DE-44B4-9373-05170450C140"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IApplicationResolver
    {
        [PreserveSig]
        int GetAppIDForShortcut(IShellItem2 item, [MarshalAs(UnmanagedType.LPWStr)] out string? id);
        void GetAppIDForShortcutObject();
        [PreserveSig]
        int GetAppIDForWindow(
            nint window, [MarshalAs(UnmanagedType.LPWStr)] out string? id, out int pinningPrevented, out int isExplicit, out int isEmbedded);
    }

    [ComImport, Guid("AA509086-5CA9-4C25-8F95-589D3C07B48A")]
    private class VirtualDesktopManager;

    [ComImport, Guid("A5CD92FF-29BE-454C-8D04-D82879FB3F1B"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IVirtualDesktopManager
    {
        void IsWindowOnCurrentVirtualDesktop();
        [PreserveSig]
        int GetWindowDesktopId(nint window, out Guid desktop);
    }

    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IPropertyStore
    {
        void GetCount();
        void GetAt();
        [PreserveSig]
        int GetValue(ref PropertyKey key, out PropVariant value);
    }

    // 沒有參數的方法不會用到，只是佔住順序，不能刪也不能調換。
    [ComImport, Guid("7E9FB0D3-919F-4307-AB2E-9B1860310C93"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IShellItem2
    {
        void BindToHandler();
        void GetParent();
        void GetDisplayName();
        void GetAttributes();
        void Compare();
        void GetPropertyStore();
        void GetPropertyStoreWithCreateObject();
        void GetPropertyStoreForKeys();
        void GetPropertyDescriptionList();
        void Update();
        void GetProperty();
        void GetCLSID();
        void GetFileTime();
        void GetInt32();
        [PreserveSig]
        int GetString(ref PropertyKey key, [MarshalAs(UnmanagedType.LPWStr)] out string? text);
        [PreserveSig]
        int GetUInt32(ref PropertyKey key, out uint number);
    }

    [DllImport("user32.dll")]
    private static extern bool EnumWindows(WindowCallback callback, nint parameter);

    [DllImport("user32.dll")]
    private static extern bool IsWindowVisible(nint window);

    [DllImport("user32.dll")]
    private static extern bool IsIconic(nint window);

    [DllImport("user32.dll")]
    private static extern nint GetWindow(nint window, uint relation);

    [DllImport("user32.dll")]
    private static extern nint GetWindowLongPtr(nint window, int index);

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(nint window, out int process);

    [DllImport("dwmapi.dll")]
    private static extern int DwmGetWindowAttribute(nint window, int attribute, out int value, int size);

    [DllImport("kernel32.dll")]
    private static extern nint OpenProcess(int access, bool inherit, int id);

    [DllImport("kernel32.dll")]
    private static extern bool CloseHandle(nint handle);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, EntryPoint = "QueryFullProcessImageNameW")]
    private static extern bool QueryFullProcessImageName(nint process, int flags, StringBuilder path, ref int size);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetApplicationUserModelId(nint process, ref int size, StringBuilder id);

    [DllImport("shell32.dll")]
    private static extern int SHGetPropertyStoreForWindow(nint window, ref Guid interfaceId, out IPropertyStore store);

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    private static extern int SHCreateItemFromParsingName(string name, nint bindContext, ref Guid interfaceId, out IShellItem2 item);

    [DllImport("shell32.dll")]
    private static extern int SHGetKnownFolderPath(
        ref Guid folder, uint flags, nint token, [MarshalAs(UnmanagedType.LPWStr)] out string? path);

    [DllImport("ole32.dll")]
    private static extern int PropVariantClear(ref PropVariant value);
}
