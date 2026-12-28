using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace TaskbarPop.Core;

internal static partial class GroupConfigLoader
{
    public const int MaxItems = 12;

    /// <summary>true 時永遠以系統管理員身分啟動；其他的值都當成沒寫。</summary>
    public const string AdminProperty = "admin";

    /// <summary>群組或 App 的自訂圖示，是 custom-icons 裡的檔名；格式不對時當成沒寫。</summary>
    public const string IconProperty = "icon";

    public static readonly JsonDocumentOptions Options = new()
    {
        AllowTrailingCommas = true,
        CommentHandling = JsonCommentHandling.Skip,
    };

    // \z 而不是 $：$ 會放過結尾的換行。
    [GeneratedRegex(@"^[a-z0-9-]{1,32}\z")]
    private static partial Regex IdPattern();

    // 只能是檔名，才不會讀到資料夾外面的檔案。
    [GeneratedRegex(@"^[a-z0-9-]{1,64}\.png\z", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
    private static partial Regex IconPattern();

    public static GroupConfig Load(string path) => Read(path)();

    /// <summary>只讀一次檔案。回傳的方法可以重複呼叫，換語言後錯誤才能改用新的語言，又不會變成另一份設定。</summary>
    public static Func<GroupConfig> Read(string path)
    {
        try
        {
            // 編輯器可能還開著檔案，所以允許別人同時寫入。
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            using var reader = new StreamReader(stream, Encoding.UTF8);
            var json = reader.ReadToEnd();
            return () => Parse(json);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return () => new GroupConfig([], [Texts.Current.CannotReadGroups(ex.Message)]);
        }
    }

    public static GroupConfig Parse(string json)
    {
        // 自己轉成 UTF-8：JsonDocument 直接收字串時，遇到不成對的代理字元會丟 JsonException 以外的例外。
        var utf8 = Encoding.UTF8.GetBytes((json ?? "").TrimStart('\uFEFF'));
        try
        {
            using var document = JsonDocument.Parse(utf8, Options);
            return ReadGroups(document.RootElement);
        }
        catch (JsonException ex)
        {
            var line = (int)(ex.LineNumber ?? 0);
            var column = CountCharacters(utf8, line, (int)(ex.BytePositionInLine ?? 0));
            return new GroupConfig([], [Texts.Current.FormatError(line + 1, column + 1)]);
        }
    }

    private static GroupConfig ReadGroups(JsonElement root)
    {
        if (Find(root, "groups") is not { ValueKind: JsonValueKind.Array } list)
            return new GroupConfig([], [Texts.Current.NoGroupsList]);

        var groups = new List<PopGroup>();
        var empty = new List<PopGroup>();
        var errors = new List<string>();
        var seen = new HashSet<string>();
        var number = 0;
        foreach (var element in list.EnumerateArray())
        {
            number++;
            var idElement = Find(element, "id");
            var id = Text(idElement);
            if (id is null || !IdPattern().IsMatch(id))
            {
                var shown = id ?? (idElement is { ValueKind: not JsonValueKind.Null and not JsonValueKind.String } raw ? raw.GetRawText() : "");
                errors.Add(Texts.Current.InvalidGroupId(number, shown));
                continue;
            }
            if (!seen.Add(id))
            {
                errors.Add(Texts.Current.DuplicateGroupId(id));
                continue;
            }

            var name = TrimmedText(element, "name") ?? id;
            var icon = Icon(element);
            if (Find(element, "items") is { ValueKind: JsonValueKind.Array } itemList && itemList.GetArrayLength() == 0)
            {
                empty.Add(new PopGroup(id, name, [], icon));
                continue;
            }
            var items = ReadItems(element, name, errors);
            if (items.Count == 0)
            {
                errors.Add(Texts.Current.GroupHasNoApps(name));
                continue;
            }
            if (items.Count > MaxItems)
            {
                errors.Add(Texts.Current.GroupHasTooManyApps(name, MaxItems));
                items.RemoveRange(MaxItems, items.Count - MaxItems);
            }
            groups.Add(new PopGroup(id, name, items, icon));
        }
        return new GroupConfig(groups, errors) { EmptyGroups = empty };
    }

    private static List<PopItem> ReadItems(JsonElement group, string groupName, List<string> errors)
    {
        var items = new List<PopItem>();
        if (Find(group, "items") is not { ValueKind: JsonValueKind.Array } list)
            return items;

        var number = 0;
        foreach (var element in list.EnumerateArray())
        {
            number++;
            var name = TrimmedText(element, "name");
            var appId = TrimmedText(element, "appId");
            var path = TrimmedText(element, "path");
            var isAdmin = Find(element, AdminProperty) is { ValueKind: JsonValueKind.True };
            var icon = Icon(element);
            if (appId is not null)
                items.Add(new PopItem(name ?? appId, appId, null, isAdmin, icon));
            else if (path is not null)
                items.Add(new PopItem(name ?? path, null, Environment.ExpandEnvironmentVariables(path), isAdmin, icon));
            else
                errors.Add(Texts.Current.AppHasNoTarget(groupName, name ?? Texts.Current.UnnamedApp(number)));
        }
        return items;
    }

    private static string? Icon(JsonElement element) =>
        TrimmedText(element, IconProperty) is { } name && IconPattern().IsMatch(name) ? name : null;

    private static JsonElement? Find(JsonElement element, string name)
    {
        if (element.ValueKind != JsonValueKind.Object)
            return null;
        JsonElement? found = null;
        foreach (var property in element.EnumerateObject())
        {
            if (string.Equals(PropertyName(property), name, StringComparison.OrdinalIgnoreCase))
                found = property.Value;
        }
        return found;
    }

    private static string? TrimmedText(JsonElement element, string name)
    {
        var text = Text(Find(element, name))?.Trim();
        return string.IsNullOrEmpty(text) ? null : text;
    }

    // "\ud800" 這種不成對的跳脫字元語法合法，取值時才丟 InvalidOperationException。
    public static string? Text(JsonElement? element)
    {
        if (element is not { ValueKind: JsonValueKind.String } value)
            return null;
        try { return value.GetString(); }
        catch (InvalidOperationException) { return null; }
    }

    private static string? PropertyName(JsonProperty property)
    {
        try { return property.Name; }
        catch (InvalidOperationException) { return null; }
    }

    /// <summary>JsonException 給的欄位是位元組數，中文字要換算成字數。</summary>
    private static int CountCharacters(byte[] utf8, int line, int bytesInLine)
    {
        var start = 0;
        for (var i = 0; i < line; i++)
        {
            var newline = Array.IndexOf(utf8, (byte)'\n', start);
            if (newline < 0)
                break;
            start = newline + 1;
        }
        var end = Math.Min(utf8.Length, start + bytesInLine);
        var count = 0;
        for (var i = start; i < end; i++)
        {
            if ((utf8[i] & 0xC0) != 0x80)
                count++;
        }
        return count;
    }
}
