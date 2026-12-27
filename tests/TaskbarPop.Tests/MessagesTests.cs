using System.Text;
using TaskbarPop.Core;

namespace TaskbarPop.Tests;

/// <summary>JSON 檔的讀取程式，用測試自己的句子。</summary>
public class MessagesTests
{
    private const string EnglishJson = """
        {
          "appCount": "{count} app | {count} apps",
          "newGroup": "New group",
          "noGroups": "Choose “@:{'newGroup'}” to start."
        }
        """;

    private static Messages Of(string json, Messages? fallback = null, bool zeroIsSingular = false) =>
        new(() => new MemoryStream(Encoding.UTF8.GetBytes(json)), fallback, zeroIsSingular);

    /// <summary>只有一句的語言。</summary>
    private static string Say(string sentence, params (string, object?)[] arguments) =>
        Of($$"""{ "it": {{System.Text.Json.JsonSerializer.Serialize(sentence)}}, "newGroup": "New group" }""").Say("it", arguments);

    [Theory]
    [InlineData(1, "1 app", "1 app")]
    [InlineData(2, "2 apps", "2 apps")]
    [InlineData(12, "12 apps", "12 apps")]
    [InlineData(0, "0 apps", "0 app")]
    public void Count_chooses_the_singular_or_the_plural(int count, string expected, string whenZeroIsSingular)
    {
        Assert.Equal(expected, Of(EnglishJson).Say("appCount", [("count", count)], count));
        Assert.Equal(whenZeroIsSingular, Of(EnglishJson, zeroIsSingular: true).Say("appCount", [("count", count)], count));
    }

    [Fact]
    public void One_form_is_used_for_every_count()
    {
        var messages = Of("""{ "appCount": "{count} 個 App" }""");

        Assert.Equal(["0 個 App", "1 個 App", "2 個 App"], new[] { 0, 1, 2 }.Select(n => messages.Say("appCount", [("count", n)], n)));
    }

    [Theory]
    [InlineData("“@:{'newGroup'}”", "“New group”")]
    [InlineData("@:{'newGroup'}@:{'newGroup'}", "New groupNew group")]
    [InlineData("a{'@'}b", "a@b")]
    [InlineData("{'|'}", "|")]
    [InlineData("a{' | '}b", "a | b")]
    [InlineData("{'{name}'} {'$'} {'}'}", "{name} $ }")]
    [InlineData("AI & Design: 100%", "AI & Design: 100%")]
    [InlineData("a \\u b", "a \\u b")]
    [InlineData("", "")]
    public void References_and_quoted_characters(string sentence, string expected) => Assert.Equal(expected, Say(sentence));

    [Fact]
    public void Arguments_are_placed_by_name_and_shown_as_they_are()
    {
        const string Odd = "{count} | @:{'ok'} {'@'} \\{ $";

        Assert.Equal($"“{Odd}” in 5, {Odd}", Say("“{app}” in {number}, {app}", ("number", 5), ("app", Odd)));
        Assert.Equal("“”", Say("“{app}”", ("app", "")));
        Assert.Equal("“”", Say("“{app}”", ("app", null)));
    }

    [Theory]
    [InlineData("{")]
    [InlineData("Add {count")]
    [InlineData("{count} }")]
    [InlineData("{}")]
    [InlineData("{0}")]
    [InlineData("{ count }")]
    [InlineData("{cuont} apps")]
    [InlineData("{'@' {count}")]
    [InlineData("a|b")]
    [InlineData("{count} app | {count} apps")]
    [InlineData("a | b | c")]
    [InlineData("a@b.c")]
    [InlineData("$5")]
    [InlineData("@:newGroup")]
    [InlineData("@.lower:{'newGroup'}")]
    public void Wrong_sentence_is_shown_as_written(string sentence) => Assert.Equal(sentence, Say(sentence, ("count", 3)));

    [Fact]
    public void Three_forms_are_shown_as_written_even_with_a_count() =>
        Assert.Equal("a | b | c", Of("""{ "it": "a | b | c" }""").Say("it", [], 1));

    [Fact]
    public void Missing_sentence_is_english_and_then_the_key()
    {
        var french = Of("""{ "ok": "D’accord", "wrong": "«@:{'nothing'}»" }""", Of(EnglishJson), zeroIsSingular: true);

        Assert.Equal("D’accord", french.Say("ok", []));
        Assert.Equal("Choose “New group” to start.", french.Say("noGroups", []));
        // 英文的句子用英文的單複數。
        Assert.Equal("0 apps", french.Say("appCount", [("count", 0)], 0));
        Assert.Equal("nothing", french.Say("nothing", []));
        Assert.Equal("«nothing»", french.Say("wrong", []));
    }

    [Fact]
    public void Sentences_that_refer_to_each_other_end_with_the_key()
    {
        var messages = Of("""{ "self": "@:{'self'}", "a": "1 @:{'b'}", "b": "2 @:{'a'}" }""");

        Assert.Equal("self", messages.Say("self", []));
        Assert.Equal("1 2 a", messages.Say("a", []));
        Assert.Equal("2 1 b", messages.Say("b", []));
    }

    [Theory]
    [InlineData("")]
    [InlineData("[]")]
    [InlineData("""{ "newGroup": null }""")]
    [InlineData("""{ "newGroup": 5 }""")]
    [InlineData("""{ "newGroup": { "a": "b" } }""")]
    [InlineData("""{ "newGroup": "Nouveau" """)]
    public void Broken_file_falls_back_to_english(string json) =>
        Assert.Equal("New group", Of(json, Of(EnglishJson)).Say("newGroup", []));

    [Fact]
    public void File_is_read_once_when_the_first_sentence_is_needed()
    {
        var reads = 0;
        var messages = new Messages(() =>
        {
            Interlocked.Increment(ref reads);
            Thread.Sleep(50);
            return new MemoryStream(Encoding.UTF8.GetBytes(EnglishJson));
        });
        Assert.Equal(0, reads);

        var said = new string[8];
        var threads = Enumerable.Range(0, said.Length).Select(i => new Thread(() => said[i] = messages.Say("newGroup", []))).ToList();
        threads.ForEach(t => t.Start());
        threads.ForEach(t => t.Join());

        Assert.Equal(Enumerable.Repeat("New group", 8), said);
        Assert.Equal(1, reads);
    }
}
