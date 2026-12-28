using System.Windows;
using System.Windows.Automation;
using TaskbarPop.Shell;

namespace TaskbarPop.UI;

internal enum PinState { Pinned, NotPinned, Unknown }

/// <summary>工作列的查詢結果；Taskbars 是找到幾條工作列。</summary>
internal sealed record TaskbarSearch(int Taskbars, IReadOnlyList<Rect> Buttons);

internal static class TaskbarLocator
{
    private static readonly TimeSpan Timeout = TimeSpan.FromMilliseconds(400);
    // 沒有人在等畫面，可以比展開時多等一點，剛啟動時才不會常常查不到。
    private static readonly TimeSpan PinTimeout = TimeSpan.FromSeconds(2);
    private static readonly string[] TaskbarClasses = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

    /// <summary>找出群組在工作列上的按鈕；找不到或逾時就以現在的滑鼠位置為準。</summary>
    public static async Task<PopAnchor> LocateAsync(string groupId)
    {
        var cursor = NativeMethods.CursorPosition();
        // UI Automation 要跨程序查詢，放在背景執行才不會卡住畫面。
        var search = Task.Run(() => FindButtons(ShortcutWriter.AppUserModelIdFor(groupId)));
        var finished = await Task.WhenAny(search, Task.Delay(Timeout));
        var button = finished == search && search.IsCompletedSuccessfully ? Nearest(search.Result.Buttons, cursor) : null;
        return button is { } found
            ? PopAnchor.FromButton(found, NativeMethods.ScreenAt(new Point(found.X + found.Width / 2, found.Y + found.Height / 2)))
            : PopAnchor.FromCursor(cursor, NativeMethods.ScreenAt(cursor));
    }

    /// <summary>群組有沒有釘選到工作列。不丟例外；沒有找到工作列、逾時或出錯都是不知道。</summary>
    public static Task<PinState> PinStateAsync(string groupId) =>
        PinStateAsync(() => FindButtons(ShortcutWriter.AppUserModelIdFor(groupId)), PinTimeout);

    internal static async Task<PinState> PinStateAsync(Func<TaskbarSearch> search, TimeSpan timeout)
    {
        try
        {
            var found = await Task.Run(search).WaitAsync(timeout);
            return found.Taskbars == 0 ? PinState.Unknown
                : found.Buttons.Count > 0 ? PinState.Pinned
                : PinState.NotPinned;
        }
        // UI Automation 跨程序查詢會丟出各種例外，無法逐一列出。
        catch (Exception)
        {
            return PinState.Unknown;
        }
    }

    internal static Rect? Nearest(IEnumerable<Rect> buttons, Point cursor)
    {
        Rect? best = null;
        var shortest = double.MaxValue;
        foreach (var button in buttons)
        {
            // 捲到看不見的按鈕沒有範圍。
            if (button.IsEmpty || button.Width <= 0 || button.Height <= 0)
                continue;
            var distance = (new Point(button.X + button.Width / 2, button.Y + button.Height / 2) - cursor).Length;
            if (distance < shortest)
                (best, shortest) = (button, distance);
        }
        return best;
    }

    private static TaskbarSearch FindButtons(string appUserModelId)
    {
        var condition = new OrCondition(
            new AndCondition(
                new PropertyCondition(AutomationElement.ClassNameProperty, "Taskbar.TaskListButtonAutomationPeer"),
                new PropertyCondition(AutomationElement.AutomationIdProperty, $"Appid: {appUserModelId}")),
            // Windows 10 的按鈕直接用 AppUserModelID 當識別碼。
            new AndCondition(
                new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Button),
                new PropertyCondition(AutomationElement.AutomationIdProperty, appUserModelId)));
        var taskbars = 0;
        var found = new List<Rect>();
        foreach (var className in TaskbarClasses)
        {
            nint taskbar = 0;
            while ((taskbar = NativeMethods.FindWindowEx(0, taskbar, className, null)) != 0)
            {
                taskbars++;
                foreach (AutomationElement button in AutomationElement.FromHandle(taskbar).FindAll(TreeScope.Descendants, condition))
                    found.Add(button.Current.BoundingRectangle);
            }
        }
        return new TaskbarSearch(taskbars, found);
    }
}
