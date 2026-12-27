using TaskbarPop.Core;

namespace TaskbarPop.Settings;

/// <summary>把 App、檔案、捷徑或資料夾加進群組。</summary>
internal static class DroppedFiles
{
    public static string AlreadyThere => Texts.Current.AlreadyInGroup;

    /// <summary>名稱用不含副檔名的檔名；資料夾用整個名稱。</summary>
    public static PopItem ToItem(string path)
    {
        var full = Path.TrimEndingDirectorySeparator(path);
        var name = Directory.Exists(full) ? Path.GetFileName(full) : Path.GetFileNameWithoutExtension(full);
        // .gitignore 去掉副檔名就沒有了；磁碟機的根目錄沒有檔名。
        if (name.Length == 0)
            name = Path.GetFileName(full) is { Length: > 0 } file ? file : full;
        return new PopItem(name, null, path);
    }

    /// <summary>照順序加到放滿為止，還沒存檔。回傳要告訴使用者的話，沒有要說的回 null。</summary>
    public static string? Add(GroupDocument document, string groupId, IReadOnlyList<string> paths) =>
        Add(document, groupId, [.. paths.Select(ToItem)]);

    public static string? Add(GroupDocument document, string groupId, IReadOnlyList<PopItem> items)
    {
        var results = items.Select(item => document.AddItem(groupId, item)).ToList();
        var left = results.Count(r => r == AddResult.Full);
        if (left > 0)
            return NotAdded(left);
        return results.Count > 0 && results.All(r => r == AddResult.AlreadyThere) ? AlreadyThere : null;
    }

    public static string NotAdded(int count) => Texts.Current.NotAllAdded(GroupConfigLoader.MaxItems, count);
}
