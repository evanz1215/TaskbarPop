using TaskbarPop.Core;

namespace TaskbarPop.Shell;

internal static class ShellTarget
{
    /// <summary>Shell 認得的名稱，取圖示和啟動共用。</summary>
    public static string For(PopItem item)
    {
        if (item.AppId is not null)
            return $@"shell:AppsFolder\{item.AppId}";
        // 設定檔裡常會用 / 寫路徑來避開跳脫字元，但 Shell 只認得反斜線。
        return Path.IsPathFullyQualified(item.Path!) ? Path.GetFullPath(item.Path!) : item.Path!;
    }

    public static bool IsUrl(PopItem item) =>
        item.AppId is null && Uri.TryCreate(item.Path, UriKind.Absolute, out var uri) && !uri.IsFile;
}
