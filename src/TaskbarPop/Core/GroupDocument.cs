using System.Security.Cryptography;
using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace TaskbarPop.Core;

internal enum SaveStatus
{
    Saved,
    /// <summary>沒有改動，所以沒有寫檔。</summary>
    Unchanged,
    /// <summary>檔案在別處改過，沒有寫；要重新載入。</summary>
    ChangedElsewhere,
    /// <summary>設定檔有錯，不能存。</summary>
    Locked,
    /// <summary>原檔不變，原因在 Reason。</summary>
    Failed,
}

/// <param name="Error">Failed 的原始例外，要寫進記錄檔。</param>
internal sealed record SaveResult(SaveStatus Status, string? Reason = null, Exception? Error = null);

internal enum AddResult
{
    Added,
    AlreadyThere,
    Full,
    NoGroup,
}

/// <summary>復原用；Content 是檔案裡原本的內容，包含不認得的屬性。</summary>
internal sealed record RemovedGroup(int Index, JsonObject Content);

/// <summary>復原用；Content 是檔案裡原本的內容，包含不認得的屬性。</summary>
/// <param name="Same">移除後群組裡還有幾個同樣的 App 或路徑；手寫的設定檔可能本來就有重複的。</param>
internal sealed record RemovedItem(string GroupId, int Index, JsonObject Content, int Same);

/// <summary>
/// 可以編輯的 groups.json：直接改原本的 JSON 內容，沒動到的部分原樣留著，只有註解與排版不保留。
/// 改動先留在記憶體，呼叫 Save 才寫檔。別處改過檔案時，重新呼叫 Load 換一份新的。
/// </summary>
internal sealed partial class GroupDocument
{
    public const int MaxGroupNameLength = 40;

    private const int BackupsToKeep = 10;

    private static readonly JsonNodeOptions NodeOptions = new() { PropertyNameCaseInsensitive = true };

    private static readonly JsonSerializerOptions Output = new()
    {
        WriteIndented = true,
        NewLine = "\n",
        Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
    };

    private static readonly UTF8Encoding StrictUtf8 = new(encoderShouldEmitUTF8Identifier: false, throwOnInvalidBytes: true);

    private readonly string _path;
    private readonly TimeProvider _clock;
    private readonly JsonObject _root;
    private byte[]? _fileContent;
    private string _savedJson;
    private bool _backedUp;

    private GroupDocument(string path, TimeProvider clock, byte[]? fileContent, JsonObject root, IReadOnlyList<string> errors)
    {
        _path = path;
        _clock = clock;
        _fileContent = fileContent;
        _root = root;
        _savedJson = Serialize(root);
        Errors = errors;
    }

    /// <summary>有任何一項時不能編輯也不能存檔，Groups 是空的。</summary>
    public IReadOnlyList<string> Errors { get; }

    /// <summary>讀不到檔案時的原始例外，要寫進記錄檔。</summary>
    public Exception? ReadError { get; private init; }

    /// <summary>照檔案的順序列出所有群組，還沒放 App 的也在內；名稱與項目和展開時看到的相同。</summary>
    public IReadOnlyList<PopGroup> Groups
    {
        get
        {
            var config = GroupConfigLoader.Parse(_root.ToJsonString());
            var groups = config.Groups.Concat(config.EmptyGroups).ToDictionary(g => g.Id);
            return [.. GroupNodes.Select(g => groups[IdOf(g)])];
        }
    }

    private JsonArray GroupArray => (JsonArray)_root["groups"]!;

    private IEnumerable<JsonObject> GroupNodes => GroupArray.Select(g => (JsonObject)g!);

    /// <summary>不丟例外。檔案不存在時當成沒有群組，第一次存檔才建立。</summary>
    public static GroupDocument Load(string path, TimeProvider? clock = null)
    {
        clock ??= TimeProvider.System;
        byte[]? content;
        try
        {
            content = SafeFile.ReadOrNull(path);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return Locked(path, clock, null, [Texts.Current.CannotReadGroups(SafeFile.Reason(ex))], ex);
        }
        if (content is null)
            return new GroupDocument(path, clock, null, EmptyRoot(), []);
        try
        {
            // 不用 StreamReader：它看到 UTF-16 的 BOM 會自己換編碼，存檔後就變成 UTF-8 了。
            var text = StrictUtf8.GetString(content).TrimStart('\uFEFF');
            List<string> errors = [.. GroupConfigLoader.Parse(text).Errors, .. DuplicateNames(text)];
            return errors.Count > 0
                ? Locked(path, clock, content, errors)
                : new GroupDocument(path, clock, content, (JsonObject)JsonNode.Parse(text, NodeOptions, GroupConfigLoader.Options)!, []);
        }
        // 例如存成 Big5：照樣讀會變成亂碼，存檔就把原本的文字弄丟了。
        catch (DecoderFallbackException)
        {
            return Locked(path, clock, content, [Texts.Current.NotUtf8]);
        }
        // "\ud800" 這種不成對的跳脫字元讀得進來，但是寫不回去。
        catch (InvalidOperationException)
        {
            return Locked(path, clock, content, [Texts.Current.IncompleteEscape]);
        }
    }

    /// <summary>檔案內容是不是和載入時或上次存檔寫入的相同；載入時讀不到檔案就回 false。</summary>
    /// <param name="fileContent">檔案不存在時是 null。</param>
    public bool IsUpToDate(byte[]? fileContent) => ReadError is null && IsSame(fileContent, _fileContent);

    /// <summary>新增空的群組，回傳 id；名稱不能用或設定檔有錯時回 null。</summary>
    public string? AddGroup(string name)
    {
        if (Errors.Count > 0 || CleanGroupName(name) is not { } clean)
            return null;
        string id;
        do
            id = $"g-{RandomNumberGenerator.GetHexString(8, lowercase: true)}";
        while (FindGroup(id) is not null);
        GroupArray.Add((JsonNode)new JsonObject(NodeOptions) { ["id"] = id, ["name"] = clean, ["items"] = new JsonArray(NodeOptions) });
        return id;
    }

    /// <summary>名稱是空的、太長或找不到群組時回 false，原本的名稱不變。</summary>
    public bool RenameGroup(string groupId, string name)
    {
        if (FindGroup(groupId) is not { } group || CleanGroupName(name) is not { } clean)
            return false;
        Rename(group, Groups.First(g => g.Id == groupId).Name, clean);
        return true;
    }

    /// <summary>找不到群組時回 null。</summary>
    public RemovedGroup? RemoveGroup(string groupId)
    {
        if (FindGroup(groupId) is not { } group)
            return null;
        var index = GroupArray.IndexOf(group);
        GroupArray.RemoveAt(index);
        return new RemovedGroup(index, group);
    }

    /// <summary>放回原本的位置；同一個 id 已經存在或設定檔有錯時回 false。</summary>
    public bool RestoreGroup(RemovedGroup removed)
    {
        if (Errors.Count > 0 || FindGroup(IdOf(removed.Content)) is not null)
            return false;
        GroupArray.Insert(Math.Min(removed.Index, GroupArray.Count), removed.Content.DeepClone());
        return true;
    }

    /// <summary>加到群組最後面；AppId 或 Path 和現有的項目相同就不加。</summary>
    public AddResult AddItem(string groupId, PopItem item)
    {
        if (FindItems(groupId) is not { } items)
            return AddResult.NoGroup;
        if (items.Any(existing => IsSame((JsonObject)existing!, item)))
            return AddResult.AlreadyThere;
        if (items.Count >= GroupConfigLoader.MaxItems)
            return AddResult.Full;
        var node = new JsonObject(NodeOptions) { ["name"] = item.Name };
        if (item.AppId is not null)
            node["appId"] = item.AppId;
        else
            node["path"] = item.Path;
        items.Add((JsonNode)node);
        return AddResult.Added;
    }

    /// <summary>名稱是空的或找不到項目時回 false，原本的名稱不變。</summary>
    public bool RenameItem(string groupId, int index, string name)
    {
        if (FindItem(groupId, index) is not { } item || Clean(name) is not { } clean)
            return false;
        Rename(item, Groups.First(g => g.Id == groupId).Items[index].Name, clean);
        return true;
    }

    /// <summary>設定要不要永遠以系統管理員身分啟動；找不到項目時回 false。</summary>
    public bool SetAdmin(string groupId, int index, bool isAdmin)
    {
        if (FindItem(groupId, index) is not { } item)
            return false;
        if (isAdmin)
            item[GroupConfigLoader.AdminProperty] = true;
        else
            item.Remove(GroupConfigLoader.AdminProperty);
        return true;
    }

    /// <summary>換掉群組的圖示，null 是恢復原本的；找不到群組時回 false。</summary>
    /// <param name="icon">custom-icons 裡的檔名。</param>
    public bool SetIcon(string groupId, string? icon) => SetIcon(FindGroup(groupId), icon);

    /// <summary>換掉 App 的圖示，null 是恢復原本的；找不到項目時回 false。</summary>
    /// <param name="icon">custom-icons 裡的檔名。</param>
    public bool SetIcon(string groupId, int index, string? icon) => SetIcon(FindItem(groupId, index), icon);

    private static bool SetIcon(JsonObject? node, string? icon)
    {
        if (node is null)
            return false;
        if (icon is null)
            node.Remove(GroupConfigLoader.IconProperty);
        else
            node[GroupConfigLoader.IconProperty] = icon;
        return true;
    }

    /// <summary>to 是移動後的位置；任何一個位置超出範圍時回 false。</summary>
    public bool MoveItem(string groupId, int from, int to)
    {
        if (FindItem(groupId, from) is not { } item || FindItem(groupId, to) is null)
            return false;
        var items = FindItems(groupId)!;
        items.RemoveAt(from);
        items.Insert(to, item);
        return true;
    }

    /// <summary>找不到項目時回 null。</summary>
    public RemovedItem? RemoveItem(string groupId, int index)
    {
        if (FindItem(groupId, index) is not { } item)
            return null;
        var items = FindItems(groupId)!;
        items.RemoveAt(index);
        return new RemovedItem(groupId, index, item, CountSame(items, item));
    }

    /// <summary>放回原本的位置；移除後又加了同一個 App 或路徑時不放回。</summary>
    public AddResult RestoreItem(RemovedItem removed)
    {
        if (FindItems(removed.GroupId) is not { } items)
            return AddResult.NoGroup;
        if (CountSame(items, removed.Content) > removed.Same)
            return AddResult.AlreadyThere;
        if (items.Count >= GroupConfigLoader.MaxItems)
            return AddResult.Full;
        items.Insert(Math.Min(removed.Index, items.Count), removed.Content.DeepClone());
        return AddResult.Added;
    }

    /// <summary>不丟例外。除了 Saved 以外，檔案都維持原狀。檔案正被別的程式使用時會等一下再試。</summary>
    /// <param name="beforeRetry">每次再試之前呼叫，測試用。</param>
    public SaveResult Save(Action? beforeRetry = null)
    {
        if (Errors.Count > 0)
            return new SaveResult(SaveStatus.Locked);
        var json = Serialize(_root);
        if (json == _savedJson)
            return new SaveResult(SaveStatus.Unchanged);
        var content = Encoding.UTF8.GetBytes(json);
        var backingUp = false;
        try
        {
            return SafeFile.RetryWhileBusy(() =>
            {
                backingUp = false;
                // 等待期間別人可能改了檔案，所以每次都要重新比對。
                if (!IsSame(SafeFile.ReadOrNull(_path), _fileContent))
                    return new SaveResult(SaveStatus.ChangedElsewhere);
                backingUp = true;
                BackUp();
                backingUp = false;
                SafeFile.Write(_path, content);
                _fileContent = content;
                _savedJson = json;
                return new SaveResult(SaveStatus.Saved);
            }, beforeRetry);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            var reason = SafeFile.Reason(ex);
            return new SaveResult(SaveStatus.Failed, backingUp ? Texts.Current.BackupFailed(reason) : reason, ex);
        }
    }

    /// <summary>每次載入後只備份一次。</summary>
    private void BackUp()
    {
        if (_backedUp)
            return;
        if (_fileContent is not null)
        {
            Backups.SaveOriginal(_path, _fileContent);
            Backups.SaveDated(_path, _fileContent, _clock.GetLocalNow().DateTime, BackupsToKeep);
        }
        _backedUp = true;
    }

    private JsonObject? FindGroup(string id) => GroupNodes.FirstOrDefault(g => IdOf(g) == id);

    private JsonArray? FindItems(string groupId) => (JsonArray?)FindGroup(groupId)?["items"];

    private JsonObject? FindItem(string groupId, int index) =>
        FindItems(groupId) is { } items && index >= 0 && index < items.Count ? (JsonObject)items[index]! : null;

    private static string IdOf(JsonObject group) => (string)group["id"]!;

    // 名稱沒變就不寫，原本沒寫 name 的才不會被補上。
    private static void Rename(JsonObject node, string shown, string name)
    {
        if (name != shown)
            node["name"] = name;
    }

    private static string? Clean(string name)
    {
        var trimmed = name.Trim();
        return trimmed.Length == 0 ? null : trimmed;
    }

    private static string? CleanGroupName(string name) =>
        Clean(name) is { Length: <= MaxGroupNameLength } clean ? clean : null;

    private static bool IsSame(JsonObject existing, PopItem item) =>
        Matches(existing["appId"], item.AppId) || Matches(existing["path"], item.Path);

    private static int CountSame(JsonArray items, JsonObject content)
    {
        var wanted = new PopItem("", Text(content["appId"]), Text(content["path"]));
        return items.Count(existing => IsSame((JsonObject)existing!, wanted));
    }

    private static bool Matches(JsonNode? existing, string? wanted) =>
        wanted is not null && Text(existing) is { } text
        && string.Equals(
            Environment.ExpandEnvironmentVariables(text), Environment.ExpandEnvironmentVariables(wanted),
            StringComparison.OrdinalIgnoreCase);

    /// <summary>不是文字或只有空白時回 null，和載入時一樣當成沒寫。</summary>
    private static string? Text(JsonNode? node) =>
        node is JsonValue value && value.TryGetValue<string>(out var text) ? Clean(text) : null;

    private static bool IsSame(byte[]? a, byte[]? b) =>
        a is null || b is null ? a == b : a.AsSpan().SequenceEqual(b);

    private static GroupDocument Locked(
        string path, TimeProvider clock, byte[]? content, IReadOnlyList<string> errors, Exception? readError = null) =>
        new(path, clock, content, EmptyRoot(), errors) { ReadError = readError };

    private static JsonObject EmptyRoot() => new(NodeOptions) { ["groups"] = new JsonArray(NodeOptions) };

    private static IEnumerable<string> DuplicateNames(string text)
    {
        JsonDocument document;
        try { document = JsonDocument.Parse(text, GroupConfigLoader.Options); }
        // 語法錯誤已經由 GroupConfigLoader 回報。
        catch (JsonException) { return []; }
        using (document)
        {
            var names = new List<string>();
            CollectDuplicates(document.RootElement, names);
            return names.Distinct().Select(Texts.Current.DuplicateProperty).ToList();
        }
    }

    private static void CollectDuplicates(JsonElement element, List<string> duplicates)
    {
        if (element.ValueKind == JsonValueKind.Array)
        {
            foreach (var child in element.EnumerateArray())
                CollectDuplicates(child, duplicates);
        }
        else if (element.ValueKind == JsonValueKind.Object)
        {
            var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var property in element.EnumerateObject())
            {
                if (!seen.Add(property.Name))
                    duplicates.Add(property.Name);
                CollectDuplicates(property.Value, duplicates);
            }
        }
    }

    private static string Serialize(JsonObject root) =>
        Escape().Replace(root.ToJsonString(Output), Unescape) + "\n";

    [GeneratedRegex(@"\\(?:u([0-9A-Fa-f]{4})|.)")]
    private static partial Regex Escape();

    // 最寬鬆的 Encoder 仍會把全形空格、罕用漢字與表情符號寫成 \u，這裡換回原本的字。
    private static string Unescape(Match match)
    {
        if (!match.Groups[1].Success)
            return match.Value;
        var c = (char)Convert.ToInt32(match.Groups[1].Value, 16);
        return char.IsControl(c) || c is '"' or '\\' ? match.Value : c.ToString();
    }
}
