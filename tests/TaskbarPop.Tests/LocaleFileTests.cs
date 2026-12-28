using System.Reflection;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using TaskbarPop.Core;

namespace TaskbarPop.Tests;

/// <summary>包進 exe 的 9 個 JSON 檔：和 Texts 的成員對得上，每一句都寫對。</summary>
public class LocaleFileTests
{
    /// <summary>每個 key 有哪些參數，照 Texts.cs 的順序。</summary>
    private static readonly OrderedDictionary<string, string[]> Members = new(
        typeof(Texts).GetMethods(BindingFlags.Public | BindingFlags.Instance | BindingFlags.DeclaredOnly)
            .OrderBy(m => m.MetadataToken)
            .Select(m => (Name: m.IsSpecialName ? m.Name["get_".Length..] : m.Name, Parameters: m.GetParameters().Select(p => p.Name!).ToArray()))
            .Select(m => KeyValuePair.Create(char.ToLowerInvariant(m.Name[0]) + m.Name[1..], m.Parameters)));

    public static TheoryData<string> EveryLanguage => [.. Languages.All.Select(l => Languages.ValueOf(l.Choice))];

    private static byte[] Read(string language)
    {
        using var file = typeof(Texts).Assembly.GetManifestResourceStream($"Locales/{language}.json")!;
        using var copy = new MemoryStream();
        file.CopyTo(copy);
        return copy.ToArray();
    }

    /// <summary>這種語言分單數與複數的句子。</summary>
    private static string[] PluralsOf(string language) => language switch
    {
        "en" or "es" or "pt-BR" => ["appCount", "notAllAdded"],
        "fr" or "de" => ["appCount", "notAllAdded", "roomForMore"],
        _ => [],
    };

    /// <summary>每個問題一句，開頭是檔名與 key。</summary>
    private static List<string> ProblemsIn(string language, string json)
    {
        var file = $"{language}.json";
        using var document = JsonDocument.Parse(json);
        var sentences = document.RootElement.EnumerateObject().Select(p => (Key: p.Name, Forms: Messages.Parse(p.Value.GetString()!))).ToList();
        var keys = sentences.Select(s => s.Key).ToList();
        var problems = new List<string>();
        problems.AddRange(Members.Keys.Except(keys).Select(key => $"{file} 少了 {key}"));
        problems.AddRange(keys.Except(Members.Keys).Select(key => $"{file} 多了 {key}"));
        problems.AddRange(keys.CountBy(key => key).Where(k => k.Value > 1).Select(k => $"{file} 的 {k.Key} 重複了"));
        if (problems.Count > 0)
            return problems;
        if (Members.Keys.Zip(keys).FirstOrDefault(k => k.First != k.Second) is { First: { } expected, Second: var actual })
            problems.Add($"{file} 的順序不對：{actual} 的位置應該是 {expected}");

        var references = sentences.ToDictionary(
            s => s.Key, s => (s.Forms ?? []).SelectMany(parts => parts).Where(p => p.Kind == PartKind.Reference).Select(p => p.Value).ToHashSet());
        bool LeadsTo(string from, string to, HashSet<string> seen) =>
            references.GetValueOrDefault(from, []).Any(next => next == to || (seen.Add(next) && LeadsTo(next, to, seen)));
        foreach (var (key, forms) in sentences)
        {
            if (forms is null)
            {
                problems.Add($"{file} 的 {key} 寫法有錯");
                continue;
            }
            foreach (var used in forms.Select(parts => parts.Where(p => p.Kind == PartKind.Argument).Select(p => p.Value).ToList()))
            {
                problems.AddRange(used.Except(Members[key]).Select(name => $"{file} 的 {key} 沒有參數 {name}"));
                problems.AddRange(Members[key].Except(used).Select(name => $"{file} 的 {key} 沒有用到 {name}"));
            }
            var expectedForms = PluralsOf(language).Contains(key) ? 2 : 1;
            if (forms.Count != expectedForms)
                problems.Add($"{file} 的 {key} 有 {forms.Count} 種寫法，應該是 {expectedForms} 種");
            problems.AddRange(references[key].Where(r => !Members.ContainsKey(r)).Select(r => $"{file} 的 {key} 引用不存在的 {r}"));
            problems.AddRange(references[key].Where(r => Members.TryGetValue(r, out var parameters) && parameters.Length > 0)
                .Select(r => $"{file} 的 {key} 引用需要參數的 {r}"));
            if (LeadsTo(key, key, []))
                problems.Add($"{file} 的 {key} 引用到自己");
        }
        return problems;
    }

    [Fact]
    public void Every_language_has_one_file() => Assert.Equal(
        ["de", "en", "es", "fr", "ja", "ko", "pt-BR", "zh-Hans", "zh-Hant"],
        typeof(Texts).Assembly.GetManifestResourceNames().Where(name => name.EndsWith(".json", StringComparison.Ordinal))
            .Select(name => name["Locales/".Length..^".json".Length]).Order(StringComparer.Ordinal));

    [Theory]
    [MemberData(nameof(EveryLanguage))]
    public void Every_sentence_matches_its_member(string language)
    {
        Assert.Equal(181, Members.Count);
        Assert.Empty(ProblemsIn(language, Encoding.UTF8.GetString(Read(language))));
    }

    [Theory]
    [InlineData("\"ok\": \"OK\",", "", "en.json 少了 ok")]
    [InlineData("\"ok\": \"OK\",", "\"ok\": \"OK\", \"okay\": \"OK\",", "en.json 多了 okay")]
    [InlineData("\"ok\": \"OK\",", "\"ok\": \"OK\", \"ok\": \"OK\",", "en.json 的 ok 重複了")]
    [InlineData("\"pages\": \"Pages\",\n  \"groupsPage\": \"Groups\",", "\"groupsPage\": \"Groups\",\n  \"pages\": \"Pages\",",
        "en.json 的順序不對：groupsPage 的位置應該是 pages")]
    [InlineData("Names can have up to {max}", "Names can have up to {mx}", "en.json 的 nameTooLong 沒有參數 mx", "en.json 的 nameTooLong 沒有用到 max")]
    [InlineData("{count} app | {count} apps", "One app | {count} apps", "en.json 的 appCount 沒有用到 count")]
    [InlineData("{count} app | {count} apps", "{count} apps", "en.json 的 appCount 有 1 種寫法，應該是 2 種")]
    [InlineData("Add {count}", "Add {count} | Add {count}", "en.json 的 addCount 有 2 種寫法，應該是 1 種")]
    [InlineData("Add {count}", "Add {count", "en.json 的 addCount 寫法有錯")]
    [InlineData("@:{'newGroup'}", "@:{'newGruop'}", "en.json 的 noGroups 引用不存在的 newGruop")]
    [InlineData("@:{'newGroup'}", "@:{'noGroups'}", "en.json 的 noGroups 引用到自己")]
    [InlineData("@:{'newGroup'}", "@:{'addCount'}", "en.json 的 noGroups 引用需要參數的 addCount")]
    public void Mistakes_are_found(string text, string mistake, params string[] expected)
    {
        var json = Encoding.UTF8.GetString(Read("en")).ReplaceLineEndings("\n");
        Assert.Contains(text, json);

        Assert.Equal(expected, ProblemsIn("en", json.Replace(text, mistake)));
    }

    [Theory]
    [MemberData(nameof(EveryLanguage))]
    public void Only_no_break_spaces_are_escaped(string language)
    {
        var content = Read(language);
        Assert.Equal((byte)'{', content[0]);
        var json = Encoding.UTF8.GetString(content);

        Assert.DoesNotContain("\u00A0", json);
        // 前面有兩個反斜線的是文字裡的 \u，不是跳脫。
        Assert.DoesNotMatch(@"(?<!\\)(?:\\\\)*\\u(?!00A0)", json);
        Assert.Equal(language == "fr", Regex.IsMatch(json, @"(?<!\\)(?:\\\\)*\\u00A0"));
    }

    [Theory]
    [MemberData(nameof(EveryLanguage))]
    public void Every_readme_lists_what_a_click_on_an_open_app_can_do(string language) => Assert.Equal(
        ["| `whenRunning` | `switch`, `launch` |"], File.ReadLines(ReadmeOf(language)).Where(line => line.Contains("`whenRunning`")));

    /// <param name="quoted">這種語言的引號，{0} 是選單上的文字。</param>
    [Theory]
    [InlineData("en", "Right-click", "“{0}”", "Shift", "middle-click")]
    [InlineData("zh-Hant", "按右鍵", "「{0}」", "Shift", "滑鼠中鍵")]
    [InlineData("zh-Hans", "右键点击", "“{0}”", "Shift", "鼠标中键")]
    [InlineData("ja", "右クリック", "「{0}」", "Shift", "中央ボタン")]
    [InlineData("ko", "오른쪽 단추", "“{0}”", "Shift", "가운데 단추")]
    [InlineData("es", "botón derecho", "“{0}”", "Mayús", "botón central")]
    [InlineData("pt-BR", "botão direito", "“{0}”", "Shift", "botão do meio")]
    [InlineData("fr", "clic droit", "« {0} »", "Maj", "bouton central")]
    [InlineData("de", "rechten Maustaste", "„{0}“", "Umschalttaste", "mittleren Maustaste")]
    public void Every_readme_lists_the_three_ways_to_open_a_new_window(
        string language, string right, string quoted, string shift, string middle)
    {
        using var texts = JsonDocument.Parse(Read(language));
        var command = string.Format(quoted, texts.RootElement.GetProperty("openNewWindow").GetString());

        var row = Assert.Single(File.ReadLines(ReadmeOf(language)), line => line.StartsWith("| ") && line.Contains(command));
        Assert.Equal([right, shift, middle], new[] { right, shift, middle }.Where(row.Contains));
    }

    [Theory]
    [MemberData(nameof(EveryLanguage))]
    public void Every_readme_lists_the_values_of_auto_update(string language) => Assert.Equal(
        ["| `autoUpdate` | `on`, `off` |"], File.ReadLines(ReadmeOf(language)).Where(line => line.Contains("`autoUpdate`")));

    /// <param name="quoted">這種語言的引號，{0} 是畫面上的文字。</param>
    [Theory]
    [InlineData("en", "“{0}”")]
    [InlineData("zh-Hant", "「{0}」")]
    [InlineData("zh-Hans", "“{0}”")]
    [InlineData("ja", "「{0}」")]
    [InlineData("ko", "“{0}”")]
    [InlineData("es", "“{0}”")]
    [InlineData("pt-BR", "“{0}”")]
    [InlineData("fr", "« {0} »")]
    [InlineData("de", "„{0}“")]
    public void Every_readme_says_that_it_connects_to_GitHub_and_how_to_turn_that_off(string language, string quoted)
    {
        using var texts = JsonDocument.Parse(Read(language));
        string Quoted(string key) => string.Format(quoted, texts.RootElement.GetProperty(key).GetString());
        var lines = File.ReadAllLines(ReadmeOf(language));

        var off = Assert.Single(Enumerable.Range(0, lines.Length), i => lines[i].StartsWith("- ") && lines[i].Contains(Quoted("autoUpdate")));
        Assert.Contains(Quoted("generalPage"), lines[off]);
        // 清單上面隔一行的那一段寫平常會做什麼。
        Assert.Contains("GitHub", lines[off - 2]);
        Assert.Contains(Quoted("checkForUpdates"), lines[off + 1]);
        Assert.Contains(Quoted("updateNow"), lines[off + 1]);
    }

    private static string ReadmeOf(string language) => language == "en"
        ? Path.Combine(Repository.Root, "README.md")
        : Path.Combine(Repository.Root, "docs", "readme", $"README.{language}.md");
}
