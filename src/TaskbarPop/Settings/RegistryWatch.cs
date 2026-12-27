using System.ComponentModel;
using System.Security;
using System.Windows.Threading;
using Microsoft.Win32;
using TaskbarPop.Host;
using TaskbarPop.UI;

namespace TaskbarPop.Settings;

/// <summary>
/// HKEY_CURRENT_USER 底下的機碼有動靜時，在建立它的 UI 執行緒上通知，包含自己寫的；內容有沒有變由收到的人判斷。
/// 只讀。機碼不存在時等它出現；看不了時只記錄，不丟例外。
/// </summary>
internal sealed class RegistryWatch : IDisposable
{
    // 改一次設定可能會寫好幾個值。
    private static readonly TimeSpan Settle = TimeSpan.FromMilliseconds(200);

    private readonly string _path;
    private readonly DispatcherTimer _timer = new() { Interval = Settle };
    private Registration? _current;
    private bool _disposed;

    public RegistryWatch(string path, Action changed)
    {
        _path = path;
        _timer.Tick += (_, _) =>
        {
            _timer.Stop();
            changed();
        };
        Watch();
    }

    public void Dispose()
    {
        _disposed = true;
        _current?.Dispose();
        _timer.Stop();
    }

    private void OnSignaled()
    {
        if (_disposed)
            return;
        var existed = _current!.IsTarget;
        _current.Dispose();
        _current = null;
        // Windows 每登記一次只通知一次。先重新登記再通知，中間的變動才不會漏掉。
        Watch();
        // 還在等機碼出現時，上層的其他變動和它無關。
        if (!existed && _current is not { IsTarget: true })
            return;
        _timer.Stop();
        _timer.Start();
    }

    private void Watch()
    {
        try
        {
            _current = Register();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or SecurityException or Win32Exception)
        {
            ErrorLog.Write(ex);
        }
    }

    /// <summary>每次都從頭找，機碼被刪掉或重建後才會看到對的那一個。</summary>
    private Registration Register()
    {
        while (true)
        {
            var path = _path;
            string? missing = null;
            RegistryKey? key;
            // 空字串是 HKEY_CURRENT_USER 本身，一定打得開。
            while ((key = Registry.CurrentUser.OpenSubKey(path)) is null)
            {
                missing = path;
                path = path[..Math.Max(0, path.LastIndexOf('\\'))];
            }

            var signal = new ManualResetEvent(false);
            var error = NativeMethods.RegNotifyChangeKeyValue(
                key.Handle, false,
                NativeMethods.NotifyThreadAgnostic | NativeMethods.NotifySubkeys | (missing is null ? NativeMethods.NotifyValues : 0),
                signal.SafeWaitHandle, true);
            // 登記上層之前，下一層可能剛好建立了，那就不會再收到通知。
            if (error == 0 && (missing is null || !Exists(missing)))
                return new Registration(key, signal, missing is null, () => _timer.Dispatcher.BeginInvoke(OnSignaled));
            key.Dispose();
            signal.Dispose();
            if (error is not (0 or NativeMethods.KeyDeleted))
                throw new Win32Exception(error);
        }
    }

    private static bool Exists(string path)
    {
        using var key = Registry.CurrentUser.OpenSubKey(path);
        return key is not null;
    }

    /// <summary>一次登記，最多通知一次。由執行緒集區等，不必自己佔一條執行緒。</summary>
    private sealed class Registration : IDisposable
    {
        private readonly RegistryKey _key;
        private readonly ManualResetEvent _signal;
        private readonly RegisteredWaitHandle _wait;

        /// <param name="isTarget">false 時看的是上層，在等機碼出現。</param>
        /// <param name="signaled">在執行緒集區呼叫。</param>
        public Registration(RegistryKey key, ManualResetEvent signal, bool isTarget, Action signaled)
        {
            (_key, _signal, IsTarget) = (key, signal, isTarget);
            _wait = ThreadPool.RegisterWaitForSingleObject(signal, (_, _) => signaled(), null, Timeout.Infinite, executeOnlyOnce: true);
        }

        public bool IsTarget { get; }

        public void Dispose()
        {
            // 關掉機碼也會觸發事件，所以要先停止等待。
            _wait.Unregister(null);
            _key.Dispose();
            _signal.Dispose();
        }
    }
}
