using System.Diagnostics;
using System.Runtime.InteropServices;
using TaskbarPop.Core;

namespace TaskbarPop.Shell;

/// <param name="Windows">所有 App 的視窗，由前到後。</param>
/// <param name="Identities">這次查到的項目身分。</param>
internal sealed record WindowSearch(IReadOnlyList<OpenWindow> Windows, IReadOnlyDictionary<PopItem, AppIdentity> Identities);

/// <summary>在背景查詢開著的視窗，以及把其中一個叫到最前面。</summary>
internal static class WindowSwitcher
{
    private const int Restore = 9;
    private const int SystemCommand = 0x112;
    private const nint RestoreCommand = 0xF120;
    // 在 UI 執行緒等，不能太久；沒有回應的 App 也不會讓畫面卡住。
    private static readonly TimeSpan RestoreTimeout = TimeSpan.FromMilliseconds(500);
    private static readonly TimeSpan RestorePoll = TimeSpan.FromMilliseconds(5);

    /// <summary>列出視窗，並查出這些項目的身分；中途停止時只有已經查到的。</summary>
    public static Task<WindowSearch> SearchAsync(IReadOnlyList<PopItem> items, CancellationToken stop)
    {
        var done = new TaskCompletionSource<WindowSearch>(TaskCreationOptions.RunContinuationsAsynchronously);
        // OpenWindows 用到的元件要在同一個 STA 執行緒建立、使用與釋放。
        var thread = new Thread(() =>
        {
            try { done.SetResult(Search(items, stop)); }
            catch (Exception ex) { done.SetException(ex); }
        }) { IsBackground = true };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        return done.Task;
    }

    /// <summary>
    /// 叫到最前面，最小化的先還原。視窗已經關掉、還原不了或 Windows 不允許時回 false。
    /// 自己的視窗還在前景時 Windows 才允許，所以要在使用者點選的當下呼叫。
    /// </summary>
    public static bool SwitchTo(nint window)
    {
        if (!IsWindow(window) || !RestoreIfMinimized(window))
            return false;
        // 被自己的對話框擋住的視窗不能操作，要叫出來的是對話框。
        return SetForegroundWindow(IsWindowEnabled(window) ? window : GetLastActivePopup(window));
    }

    private static WindowSearch Search(IReadOnlyList<PopItem> items, CancellationToken stop)
    {
        using var windows = new OpenWindows();
        var open = windows.List();
        var identities = new Dictionary<PopItem, AppIdentity>();
        foreach (var item in items)
        {
            if (stop.IsCancellationRequested)
                break;
            identities[item] = windows.IdentityOf(item) with { CanRunAsAdmin = OpenWindows.CanRunAsAdmin(item) };
        }
        return new WindowSearch(open, identities);
    }

    private static bool RestoreIfMinimized(nint window)
    {
        if (!IsIconic(window))
            return true;
        // ShowWindow 會等對方處理完，對方沒有回應時就一直等下去。
        // 系統管理員身分的視窗不接受 ShowWindowAsync，但接受和標題列選單相同的「還原」命令。
        if (!ShowWindowAsync(window, Restore) && !PostMessage(window, SystemCommand, RestoreCommand, 0))
            return false;
        var waiting = Stopwatch.StartNew();
        while (IsIconic(window))
        {
            if (waiting.Elapsed > RestoreTimeout)
                return false;
            Thread.Sleep(RestorePoll);
        }
        return true;
    }

    [DllImport("user32.dll")]
    private static extern bool IsWindow(nint window);

    [DllImport("user32.dll")]
    private static extern bool IsIconic(nint window);

    [DllImport("user32.dll")]
    private static extern bool IsWindowEnabled(nint window);

    [DllImport("user32.dll")]
    private static extern nint GetLastActivePopup(nint window);

    [DllImport("user32.dll")]
    private static extern bool ShowWindowAsync(nint window, int command);

    [DllImport("user32.dll", EntryPoint = "PostMessageW")]
    private static extern bool PostMessage(nint window, int message, nint wParam, nint lParam);

    [DllImport("user32.dll")]
    private static extern bool SetForegroundWindow(nint window);
}
