using System.ComponentModel;
using System.Runtime.InteropServices;
using TaskbarPop.Core;

namespace TaskbarPop.Update;

/// <summary>決定現在能不能連線、能不能安裝的條件。每次都重新問，而且會在背景執行緒呼叫。</summary>
internal sealed record UpdateConditions(
    Func<bool> IsAutomatic, Func<bool> IsMetered, Func<TimeSpan> IdleTime, Func<bool> IsFullScreen, Func<bool> IsGroupOpen, Func<bool> IsSettingsOpen)
{
    public static UpdateConditions ForCurrentUser(Func<bool> isGroupOpen, Func<bool> isSettingsOpen) => new(
        // 暫時讀不到時當成關閉，不能在不確定時自己連線。
        () => PopSettings.TryLoad(AppPaths.SettingsFile)?.AutoUpdate == AutoUpdateChoice.On,
        UpdateNative.IsMetered, UpdateNative.IdleTime, UpdateNative.IsFullScreen, isGroupOpen, isSettingsOpen);
}

internal static class UpdateNative
{
    /// <summary>多久沒有動鍵盤與滑鼠。</summary>
    public static TimeSpan IdleTime()
    {
        var last = new LastInput { Size = Marshal.SizeOf<LastInput>() };
        if (!GetLastInputInfo(ref last))
            throw new Win32Exception();
        // 兩個都是約 49.7 天就從 0 開始的 32 位元毫秒數，相減時不管溢位才會對。
        return TimeSpan.FromMilliseconds(unchecked((uint)Environment.TickCount - last.Time));
    }

    // 問不到時當成有，寧可晚一點再裝。
    public static bool IsFullScreen() => SHQueryUserNotificationState(out var state) != 0 || IsFullScreen(state);

    /// <summary>有程式占滿螢幕、全螢幕的 Direct3D 程式、簡報模式。鎖定畫面不算。</summary>
    internal static bool IsFullScreen(int state) => state is 2 or 3 or 4;

    public static bool IsMetered()
    {
        try
        {
            var manager = (INetworkCostManager)new NetworkListManager();
            try
            {
                manager.GetCost(out var cost, 0);
                return IsMetered(cost);
            }
            finally
            {
                Marshal.ReleaseComObject(manager);
            }
        }
        // 服務沒有執行時問不到，當成一般的網路，否則永遠不會更新。
        catch (COMException)
        {
            return false;
        }
    }

    /// <summary>有固定用量、照用量計費、超過用量或漫遊。</summary>
    internal static bool IsMetered(uint cost) => (cost & (0x2 | 0x4 | 0x10000 | 0x40000)) != 0;

    [StructLayout(LayoutKind.Sequential)]
    private struct LastInput
    {
        public int Size;
        public uint Time;
    }

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool GetLastInputInfo(ref LastInput info);

    [DllImport("shell32.dll")]
    private static extern int SHQueryUserNotificationState(out int state);

    [ComImport, Guid("DCB00C01-570F-4A9B-8D69-199FDBA5723B")]
    private class NetworkListManager;

    // 只宣告用到的第一個方法。
    [ComImport, Guid("DCB00008-570F-4A9B-8D69-199FDBA5723B"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface INetworkCostManager
    {
        void GetCost(out uint cost, nint destination);
    }
}
