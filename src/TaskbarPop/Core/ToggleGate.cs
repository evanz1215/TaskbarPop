namespace TaskbarPop.Core;

/// <summary>
/// 展開中按同一個工作列圖示時，視窗會先失焦收合，之後才收到開啟要求；這裡判斷那個要求其實是要收合。
/// now 是單調遞增的時間，例如 Environment.TickCount64 換成的 TimeSpan。
/// </summary>
internal sealed class ToggleGate
{
    private static readonly TimeSpan Window = TimeSpan.FromMilliseconds(1000);

    private (string GroupId, TimeSpan At)? _closed;

    public void OnClosedByDeactivation(string groupId, bool cursorOverOwnButton, TimeSpan now) =>
        _closed = cursorOverOwnButton ? (groupId, now) : null;

    public bool ShouldOpen(string groupId, TimeSpan now)
    {
        var closed = _closed;
        _closed = null;
        return closed is not { } c || c.GroupId != groupId || now - c.At > Window;
    }
}
