using System.Runtime.InteropServices;
using Microsoft.Win32;
using TaskbarPop.Host;

namespace TaskbarPop.Shell;

/// <summary>請 Windows 把目前的程式釘選到工作列；測試時換成假的，不會真的跳出確認。</summary>
internal interface ITaskbarPin
{
    /// <summary>這個版本的 Windows 能不能由桌面程式請求釘選。</summary>
    bool IsSupported { get; }

    /// <summary>現在請求會不會跳出確認。開始功能表剛放好捷徑時，要過一下才會是 true。</summary>
    bool IsAllowed { get; }

    /// <summary>換掉這個程序的 AppUserModelID，釘選的就是這個識別碼在開始功能表的捷徑。</summary>
    void UseAppId(string appId);

    /// <summary>要在 UI 執行緒呼叫，而且視窗要在前景。使用者按「是」或已經釘選時是 true。</summary>
    Task<bool> RequestAsync();

    /// <summary>直接改工作列，不會請使用者確認，也能取消釘選。只有 Windows 10 的做法是這樣。</summary>
    bool IsDirect => false;

    /// <summary>取消釘選這個識別碼的群組；本來就沒有釘選時也是 true。IsDirect 是 false 時不能呼叫。</summary>
    Task<bool> UnpinAsync(string appId) => throw new NotSupportedException();
}

/// <summary>
/// 直接用 COM 呼叫 Windows.UI.Shell.TaskbarManager。投影元件有 26 MB，也會影響啟動，所以自己宣告用到的部分。
/// </summary>
internal sealed class TaskbarPin : ITaskbarPin
{
    // 有些版本的 Windows 要微軟核發的權杖才能用。判斷方式與值的名稱照微軟的文件：
    // https://learn.microsoft.com/windows/apps/develop/windows-integration/pin-to-taskbar
    private const string TokenKey = @"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModel\LimitedAccessFeatures\com.microsoft.windows.taskbar.pin";
    private const string TokenValue = "4096B239A7295B635C090E647E867B5707DA6AB6CB78340B01FE4E0C8F4953D4";

    private readonly Lazy<bool> _isSupported = new(CheckSupport);

    public bool IsSupported => _isSupported.Value;

    public bool IsAllowed
    {
        get
        {
            Manager().GetIsPinningAllowed(out var allowed);
            return allowed;
        }
    }

    public void UseAppId(string appId) => HostNative.SetCurrentProcessExplicitAppUserModelID(appId);

    public Task<bool> RequestAsync()
    {
        Manager().RequestPinCurrentAppAsync(out var operation);
        return Finish(operation);
    }

    /// <summary>目前的 AppUserModelID 有沒有釘選。程式用 TaskbarLocator 查，這裡只給測試確認 COM 宣告正確。</summary>
    internal Task<bool> IsCurrentAppPinnedAsync()
    {
        Manager().IsCurrentAppPinnedAsync(out var operation);
        return Finish(operation);
    }

    internal static bool NeedsToken(RegistryKey root, string path)
    {
        using var key = root.OpenSubKey(path);
        return key?.GetValue(TokenValue) is int and not 0;
    }

    private static bool CheckSupport()
    {
        try
        {
            if (NeedsToken(Registry.LocalMachine, TokenKey) || Factory() is not ITaskbarManagerDesktopAppSupportStatics)
                return false;
            Manager().GetIsSupported(out var supported);
            return supported;
        }
        // 舊版 Windows 沒有這個類別或介面，HRESULT 會被轉成各種例外型別；都當成不支援。
        catch (Exception)
        {
            return false;
        }
    }

    // 每次重新取得，AppUserModelID 換掉之後才一定是照新的判斷。
    private static ITaskbarManager Manager()
    {
        ((ITaskbarManagerStatics)Factory()).GetDefault(out var manager);
        return manager;
    }

    private static object Factory()
    {
        const string className = "Windows.UI.Shell.TaskbarManager";
        WindowsCreateString(className, className.Length, out var name);
        try
        {
            var id = typeof(ITaskbarManagerStatics).GUID;
            RoGetActivationFactory(name, ref id, out var factory);
            return factory;
        }
        finally
        {
            _ = WindowsDeleteString(name);
        }
    }

    private static Task<bool> Finish(IBooleanOperation operation)
    {
        // 結果會在別的執行緒回來，不能在那裡接著執行等待的人。
        var done = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        operation.SetCompleted(new Completion(done));
        return done.Task;
    }

    private sealed class Completion(TaskCompletionSource<bool> done) : IBooleanCompletedHandler
    {
        public void Invoke(IBooleanOperation operation, int status)
        {
            try
            {
                operation.GetResults(out var result);
                done.TrySetResult(result);
            }
            // 失敗或取消時 GetResults 會丟例外，要交給等待的人。
            catch (Exception ex)
            {
                done.TrySetException(ex);
            }
        }
    }

    // WinRT 介面最前面都有 IInspectable 的三個方法。.NET 不再支援 InterfaceIsIInspectable，所以自己空出位置；順序不能改。
    [ComImport, Guid("DB32AB74-DE52-4FE6-B7B6-95FF9F8395DF"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface ITaskbarManagerStatics
    {
        void GetIids();
        void GetRuntimeClassName();
        void GetTrustLevel();
        void GetDefault(out ITaskbarManager manager);
    }

    /// <summary>沒有自己的方法，查得到就代表桌面程式可以用。</summary>
    [ComImport, Guid("CDFEFD63-E879-4134-B9A7-8283F05F9480"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface ITaskbarManagerDesktopAppSupportStatics;

    [ComImport, Guid("87490A19-1AD9-49F4-B2E8-86738DC5AC40"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface ITaskbarManager
    {
        void GetIids();
        void GetRuntimeClassName();
        void GetTrustLevel();
        void GetIsSupported([MarshalAs(UnmanagedType.U1)] out bool value);
        void GetIsPinningAllowed([MarshalAs(UnmanagedType.U1)] out bool value);
        void IsCurrentAppPinnedAsync(out IBooleanOperation operation);
        void IsAppListEntryPinnedAsync(nint entry, out IBooleanOperation operation);
        void RequestPinCurrentAppAsync(out IBooleanOperation operation);
    }

    /// <summary>IAsyncOperation&lt;Boolean&gt;</summary>
    [ComImport, Guid("CDB5EFB3-5788-509D-9BE1-71CCB8A3362A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IBooleanOperation
    {
        void GetIids();
        void GetRuntimeClassName();
        void GetTrustLevel();
        void SetCompleted(IBooleanCompletedHandler handler);
        void GetCompleted(out IBooleanCompletedHandler handler);
        void GetResults([MarshalAs(UnmanagedType.U1)] out bool result);
    }

    /// <summary>AsyncOperationCompletedHandler&lt;Boolean&gt;，委派沒有 IInspectable 的方法。</summary>
    [ComImport, Guid("C1D3D1A2-AE17-5A5F-B5A2-BDCC8844889A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IBooleanCompletedHandler
    {
        void Invoke(IBooleanOperation operation, int status);
    }

    [DllImport("combase.dll", PreserveSig = false)]
    private static extern void RoGetActivationFactory(nint className, ref Guid interfaceId, [MarshalAs(UnmanagedType.IUnknown)] out object factory);

    [DllImport("combase.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    private static extern void WindowsCreateString(string text, int length, out nint handle);

    [DllImport("combase.dll")]
    private static extern int WindowsDeleteString(nint handle);
}
