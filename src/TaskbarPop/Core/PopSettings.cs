using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;

namespace TaskbarPop.Core;

// 成員名稱的小寫就是 settings.json 裡的值；語言例外，見 Languages.ValueOf。
internal enum PopStyle
{
    Circle,
    Fan,
    Bare,
}

internal enum PopFeel
{
    Smooth,
    Soft,
    Bouncy,
}

/// <summary>使用者選的主題；System 是照 Windows 的設定。</summary>
internal enum ThemeChoice
{
    System,
    Light,
    Dark,
}

/// <summary>點已經開著的 App 時要做什麼：切換到它的視窗，或照樣啟動。</summary>
internal enum RunningChoice
{
    Switch,
    Launch,
}

/// <summary>On 時自己檢查、下載並安裝新版；Off 時不會自己連線。</summary>
internal enum AutoUpdateChoice
{
    On,
    Off,
}

internal sealed record PopSettings(
    PopStyle Style, PopFeel Feel, ThemeChoice Theme = ThemeChoice.System, LanguageChoice Language = LanguageChoice.System,
    RunningChoice WhenRunning = RunningChoice.Switch, AutoUpdateChoice AutoUpdate = AutoUpdateChoice.On)
{
    /// <summary>不丟例外；讀不到或不認得的欄位各自用預設值。</summary>
    public static PopSettings Load(string path) => TryLoad(path) ?? new PopSettings(PopStyle.Circle, PopFeel.Soft);

    /// <summary>和 Load 相同，但是檔案在而暫時讀不到時回 null，才分得出是不是真的改了。</summary>
    public static PopSettings? TryLoad(string path)
    {
        byte[]? content;
        try
        {
            content = SafeFile.ReadOrNull(path);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return null;
        }
        OrderedDictionary<string, JsonElement> fields = [];
        try
        {
            if (content is not null)
                fields = Parse(content);
        }
        catch (Exception ex) when (ex is JsonException or InvalidOperationException)
        {
        }
        return new PopSettings(
            Pick(fields, "style", PopStyle.Circle, NameOf), Pick(fields, "feel", PopFeel.Soft, NameOf),
            Pick(fields, "theme", ThemeChoice.System, NameOf), Pick(fields, "language", LanguageChoice.System, Languages.ValueOf),
            Pick(fields, "whenRunning", RunningChoice.Switch, NameOf), Pick(fields, "autoUpdate", AutoUpdateChoice.On, NameOf));
    }

    /// <summary>
    /// 只改風格，其他內容不動。檔案正被別的程式使用時會等一下再試；
    /// 寫不進去時丟 IOException 或 UnauthorizedAccessException，原本的檔案不變。
    /// </summary>
    /// <param name="beforeRetry">每次再試之前呼叫，測試用。</param>
    public static void SaveStyle(string path, PopStyle style, Action? beforeRetry = null) =>
        Save(path, "style", NameOf(style), beforeRetry);

    /// <summary>只改手感，其他和 SaveStyle 相同。</summary>
    public static void SaveFeel(string path, PopFeel feel, Action? beforeRetry = null) =>
        Save(path, "feel", NameOf(feel), beforeRetry);

    /// <summary>只改主題，其他和 SaveStyle 相同。</summary>
    public static void SaveTheme(string path, ThemeChoice theme, Action? beforeRetry = null) =>
        Save(path, "theme", NameOf(theme), beforeRetry);

    /// <summary>只改語言，其他和 SaveStyle 相同。</summary>
    public static void SaveLanguage(string path, LanguageChoice language, Action? beforeRetry = null) =>
        Save(path, "language", Languages.ValueOf(language), beforeRetry);

    /// <summary>只改點開著的 App 時要做什麼，其他和 SaveStyle 相同。</summary>
    public static void SaveWhenRunning(string path, RunningChoice whenRunning, Action? beforeRetry = null) =>
        Save(path, "whenRunning", NameOf(whenRunning), beforeRetry);

    /// <summary>只改要不要自動更新，其他和 SaveStyle 相同。</summary>
    public static void SaveAutoUpdate(string path, AutoUpdateChoice autoUpdate, Action? beforeRetry = null) =>
        Save(path, "autoUpdate", NameOf(autoUpdate), beforeRetry);

    private static void Save(string path, string field, string value, Action? beforeRetry)
    {
        byte[]? backedUp = null;
        SafeFile.RetryWhileBusy(() =>
        {
            // 展開端與設定視窗是兩個程序，每次寫之前一定要重讀。
            OrderedDictionary<string, JsonElement> fields = [];
            if (SafeFile.ReadOrNull(path) is { } content)
            {
                try { fields = Parse(content); }
                catch (Exception ex) when (ex is JsonException or InvalidOperationException)
                {
                    // 再試時內容沒變就不用再備份一份。
                    if (backedUp is null || !content.AsSpan().SequenceEqual(backedUp))
                        Backups.SaveDated(path, content, DateTime.Now);
                    backedUp = content;
                }
            }
            fields[field] = JsonElement.Parse($"\"{value}\"");
            var body = string.Join(", ", fields.Select(f =>
                $"\"{JsonEncodedText.Encode(f.Key, JavaScriptEncoder.UnsafeRelaxedJsonEscaping)}\": {f.Value.GetRawText()}"));
            SafeFile.Write(path, Encoding.UTF8.GetBytes($"{{ {body} }}\n"));
            return true;
        }, beforeRetry);
    }

    /// <summary>不是 JSON 物件時丟 JsonException 或 InvalidOperationException。</summary>
    private static OrderedDictionary<string, JsonElement> Parse(byte[] content)
    {
        using var reader = new StreamReader(new MemoryStream(content), Encoding.UTF8);
        using var document = JsonDocument.Parse(reader.ReadToEnd());
        var fields = new OrderedDictionary<string, JsonElement>();
        foreach (var property in document.RootElement.EnumerateObject())
            fields[property.Name] = property.Value.Clone();
        return fields;
    }

    private static T Pick<T>(
        OrderedDictionary<string, JsonElement> fields, string field, T fallback, Func<T, string> nameOf) where T : struct, Enum
    {
        if (!fields.TryGetValue(field, out var element) || GroupConfigLoader.Text(element) is not { } text)
            return fallback;
        foreach (var value in Enum.GetValues<T>())
        {
            if (nameOf(value) == text)
                return value;
        }
        return fallback;
    }

    private static string NameOf<T>(T value) where T : struct, Enum => value.ToString().ToLowerInvariant();
}
