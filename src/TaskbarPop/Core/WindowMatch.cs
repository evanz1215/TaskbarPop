namespace TaskbarPop.Core;

/// <summary>工作列上的一個視窗。</summary>
/// <param name="Id">工作列分組用的識別碼；null 是工作列的判斷方式不能用，視窗自己也沒有設定。</param>
/// <param name="Exe">執行檔的完整路徑，查不到時是 null。</param>
internal sealed record OpenWindow(nint Handle, string? Id, string? Exe, bool IsTopmost = false, bool IsMinimized = false);

/// <summary>群組裡的項目用什麼認出它的視窗；檔案、資料夾與網址兩個都是 null，對不到任何視窗。</summary>
/// <param name="Target">啟動目標的完整路徑。</param>
/// <param name="HasArguments">啟動目標帶參數，同一個執行檔可能是好幾個不同的項目。</param>
/// <param name="IsPath">項目是用路徑加入的，不是 appId。</param>
/// <param name="NotFound">這次沒查到，例如網路上的捷徑暫時連不上，之後要再查。</param>
/// <param name="CanRunAsAdmin">可以用系統管理員身分啟動。</param>
internal sealed record AppIdentity(
    string? Id, string? Target, bool HasArguments = false, bool IsPath = false, bool NotFound = false,
    bool CanRunAsAdmin = false)
{
    public static AppIdentity None { get; } = new(null, null);
}

/// <summary>決定視窗會不會出現在工作列上的條件。</summary>
internal readonly record struct WindowTraits
{
    public bool IsVisible { get; init; }
    /// <summary>App 自己要求放上工作列，不管下面三項。</summary>
    public bool IsForced { get; init; }
    public bool IsTool { get; init; }
    public bool IsNoActivate { get; init; }
    public bool HasOwner { get; init; }
    /// <summary>DWMWA_CLOAKED：0 是沒有隱藏，1 是 App 自己隱藏，2 是 Windows 隱藏。</summary>
    public int Cloak { get; init; }
    /// <summary>有虛擬桌面編號。</summary>
    public bool HasDesktop { get; init; }
}

/// <summary>視窗屬於哪個 App、要切換到哪一個。規則寫在這裡，實際的視窗由 OpenWindows 列出。</summary>
internal static class WindowMatch
{
    /// <summary>Windows 隱藏的視窗：在別的虛擬桌面，或 App 已經關掉。</summary>
    public const int CloakedByShell = 2;

    public static bool IsOnTaskbar(WindowTraits window) =>
        window.IsVisible
        && (window.IsForced || !(window.IsTool || window.IsNoActivate || window.HasOwner))
        // 已經關掉的 App 留下的視窗沒有虛擬桌面編號。
        && (window.Cloak == 0 || (window.Cloak == CloakedByShell && window.HasDesktop));

    public static bool Belongs(OpenWindow window, AppIdentity app)
    {
        if (Same(window.Id, app.Id))
            return true;
        if (app.HasArguments)
            return false;
        if (Same(window.Id, app.Target))
            return true;
        // appId 項目有識別碼可比時不看執行檔，否則 Edge 的網頁 App 會被當成 Edge。
        return (app.IsPath || window.Id is null) && Same(window.Exe, app.Target);
    }

    /// <summary>點 App 時要切換到的視窗；沒有開著時是 null。</summary>
    /// <param name="frontToBack">所有 App 的視窗，由前到後。</param>
    public static OpenWindow? Choose(IReadOnlyList<OpenWindow> frontToBack, AppIdentity app)
    {
        var own = frontToBack.Where(window => Belongs(window, app)).ToList();
        // 置頂的視窗永遠排在前面，不代表正在使用。
        var front = frontToBack.FirstOrDefault(window => !window.IsTopmost && !window.IsMinimized);
        if (front is null || !own.Contains(front))
            return own.FirstOrDefault();
        // 已經在用這個 App，換到最久沒用的，連點才能輪流看完每個視窗。
        return own.LastOrDefault(window => window != front) ?? front;
    }

    private static bool Same(string? a, string? b) =>
        !string.IsNullOrEmpty(a) && string.Equals(a, b, StringComparison.OrdinalIgnoreCase);
}
