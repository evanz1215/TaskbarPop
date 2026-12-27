using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using TaskbarPop.Core;

namespace TaskbarPop.Host;

/// <summary>第一次寫入的 groups.json。名稱用當時的語言，之後就是使用者的資料。</summary>
internal static class DefaultGroups
{
    private static readonly JsonSerializerOptions Readable = new() { Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping };

    /// <summary>沒有畫面可以勾選，所以只有一個 App 的建議也寫入。</summary>
    public static string ToJson(IReadOnlyList<PopItem> installed) =>
        FileContent([.. Suggestions.For(installed, Texts.Current).Select(s => s.Group)]);

    /// <summary>新的 groups.json 的內容，--install 與歡迎畫面共用。每個 App 都要有 AppId；一行一個，手動改比較方便。</summary>
    public static string FileContent(IReadOnlyList<PopGroup> groups)
    {
        var parts = groups
            .Select(g => $"    {{\n      \"id\": {Quote(g.Id)},\n      \"name\": {Quote(g.Name)},\n      \"items\": [\n"
                + string.Join(",\n", g.Items.Select(i => $"        {{ \"name\": {Quote(i.Name)}, \"appId\": {Quote(i.AppId!)} }}"))
                + "\n      ]\n    }")
            .ToList();
        return parts.Count == 0
            ? "{\n  \"groups\": []\n}\n"
            : $"{{\n  \"groups\": [\n{string.Join(",\n", parts)}\n  ]\n}}\n";
    }

    /// <summary>已經有檔案時不動它，回傳有沒有寫入。</summary>
    /// <param name="listInstalled">需要時才呼叫，列出已安裝的 App 要一點時間。</param>
    public static bool WriteIfMissing(string path, Func<IReadOnlyList<PopItem>> listInstalled)
    {
        if (File.Exists(path))
            return false;
        // 先列好再建立檔案，列不出來時才不會留下空的檔案。
        var json = ToJson(listInstalled());
        Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(path))!);
        using var stream = new FileStream(path, FileMode.CreateNew);
        stream.Write(Encoding.UTF8.GetBytes(json));
        return true;
    }

    private static string Quote(string text) => JsonSerializer.Serialize(text, Readable);
}
