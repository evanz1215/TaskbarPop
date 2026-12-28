namespace TaskbarPop.Core;

/// <summary>AppId 與 Path 恰好有一個有值；Path 已展開環境變數。</summary>
/// <param name="IsAdmin">永遠以系統管理員身分啟動。</param>
/// <param name="Icon">自訂圖示在 custom-icons 裡的檔名；null 時用 App 原本的圖示。</param>
internal sealed record PopItem(string Name, string? AppId, string? Path, bool IsAdmin = false, string? Icon = null);

/// <param name="Icon">自訂圖示在 custom-icons 裡的檔名；null 時用前四個 App 拼成的圖示。</param>
internal sealed record PopGroup(string Id, string Name, IReadOnlyList<PopItem> Items, string? Icon = null);

/// <summary>Groups 只有可以展開的群組；EmptyGroups 是還沒放 App 的群組，不算錯誤。</summary>
internal sealed record GroupConfig(IReadOnlyList<PopGroup> Groups, IReadOnlyList<string> Errors)
{
    public IReadOnlyList<PopGroup> EmptyGroups { get; init; } = [];
}
