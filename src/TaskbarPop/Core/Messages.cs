using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace TaskbarPop.Core;

internal enum PartKind
{
    Text,
    Argument,
    Reference,
}

/// <summary>句子的一段：照樣顯示的文字、要代入的參數名稱，或引用的 key。</summary>
internal readonly record struct Part(PartKind Kind, string Value);

/// <summary>一種語言的所有句子，寫法是 vue-i18n 訊息語法的子集，見 docs/i18n-spec.md 的「JSON 檔」。</summary>
/// <param name="open">打開 JSON 檔；第一次要用句子時才讀，只讀一次。</param>
/// <param name="fallback">找不到句子時改用的語言。</param>
/// <param name="zeroIsSingular">0 也用單數的寫法。</param>
internal sealed partial class Messages(Func<Stream> open, Messages? fallback = null, bool zeroIsSingular = false)
{
    private readonly Lazy<Dictionary<string, string>> _sentences = new(() => Read(open));

    // " | " 要排在一般文字前面，否則它的空格會先被當成文字。
    [GeneratedRegex(@"\G(?:(?<or> \| )|@:\{'(?<key>[^']+)'\}|\{'(?<literal>[^']*)'\}|\{(?<name>[a-zA-Z]\w*)\}|(?<text>(?:(?! \| )[^{}@$|])+))")]
    private static partial Regex Token();

    /// <summary>代入參數後的句子。找不到時用另一種語言，都沒有就回 key；寫錯的句子照原文回傳。</summary>
    /// <param name="count">決定用單數還是複數的數字；不分的句子是 null。</param>
    public string Say(string key, (string Name, object? Value)[] arguments, int? count = null) => Say(key, arguments, count, []);

    /// <param name="saying">正在組的句子，由外到內；引用到其中一句就是循環。</param>
    private string Say(string key, (string Name, object? Value)[] arguments, int? count, string[] saying)
    {
        if (saying.Contains(key))
            return key;
        if (!_sentences.Value.TryGetValue(key, out var sentence))
            return fallback?.Say(key, arguments, count, saying) ?? key;
        if (Parse(sentence) is not { } forms || (forms.Count > 1 && count is null))
            return sentence;

        var singular = count == 1 || (count == 0 && zeroIsSingular);
        var text = new StringBuilder();
        foreach (var (kind, value) in singular ? forms[0] : forms[^1])
        {
            switch (kind)
            {
                case PartKind.Text:
                    text.Append(value);
                    break;
                case PartKind.Reference:
                    text.Append(Say(value, arguments, count, [.. saying, key]));
                    break;
                default:
                    var index = Array.FindIndex(arguments, a => a.Name == value);
                    if (index < 0)
                        return sentence;
                    text.Append($"{arguments[index].Value}");
                    break;
            }
        }
        return text.ToString();
    }

    /// <summary>一種或兩種寫法（單數、複數）；寫錯時回 null。</summary>
    internal static List<List<Part>>? Parse(string sentence)
    {
        List<List<Part>> forms = [[]];
        for (var at = 0; at < sentence.Length;)
        {
            var token = Token().Match(sentence, at);
            if (!token.Success)
                return null;
            at += token.Length;
            if (token.Groups["or"].Success)
                forms.Add([]);
            else if (token.Groups["key"] is { Success: true } key)
                forms[^1].Add(new Part(PartKind.Reference, key.Value));
            else if (token.Groups["name"] is { Success: true } name)
                forms[^1].Add(new Part(PartKind.Argument, name.Value));
            else
                forms[^1].Add(new Part(PartKind.Text, token.Groups["literal"].Value + token.Groups["text"].Value));
        }
        return forms.Count <= 2 ? forms : null;
    }

    /// <summary>檔案有錯時只留下讀得到的句子，其他改用另一種語言；測試會先擋下。</summary>
    private static Dictionary<string, string> Read(Func<Stream> open)
    {
        var sentences = new Dictionary<string, string>();
        try
        {
            using var file = open();
            using var document = JsonDocument.Parse(file);
            foreach (var property in document.RootElement.EnumerateObject())
            {
                if (property.Value.GetString() is { } sentence)
                    sentences[property.Name] = sentence;
            }
        }
        catch (Exception ex) when (ex is JsonException or InvalidOperationException)
        {
        }
        return sentences;
    }
}
