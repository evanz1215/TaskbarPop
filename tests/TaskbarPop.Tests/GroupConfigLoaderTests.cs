using System.Text;
using TaskbarPop.Core;

namespace TaskbarPop.Tests;

public class GroupConfigLoaderTests
{
    private const string GoodGroup = """{ "id": "ok", "name": "好的", "items": [ { "name": "A", "appId": "a" } ] }""";

    private static string Items(int count) =>
        string.Join(",", Enumerable.Range(1, count).Select(i => $$"""{ "name": "App{{i}}", "appId": "id{{i}}" }"""));

    [Fact]
    public void Reads_groups_with_comments_trailing_commas_and_any_property_case()
    {
        var config = GroupConfigLoader.Parse("""
            {
              // 註解
              "Groups": [
                { "ID": "dev", "Name": "開發", "Items": [
                  { "name": "VS Code", "APPID": "Microsoft.VisualStudioCode" },
                  { "name": "My App", "path": "%SystemRoot%\\x.lnk" },
                  { "name": "Both", "appId": "both", "path": "C:\\both.exe" },
                ] },
              ],
            }
            """);

        Assert.Empty(config.Errors);
        var group = Assert.Single(config.Groups);
        Assert.Equal("dev", group.Id);
        Assert.Equal("開發", group.Name);
        Assert.Equal(
            [
                new PopItem("VS Code", "Microsoft.VisualStudioCode", null),
                new PopItem("My App", null, Environment.GetEnvironmentVariable("SystemRoot") + @"\x.lnk"),
                new PopItem("Both", "both", null),
            ],
            group.Items);
    }

    [Theory]
    [InlineData("true", true)]
    [InlineData("false", false)]
    [InlineData("\"true\"", false)]
    [InlineData("1", false)]
    [InlineData("null", false)]
    public void Administrator_is_only_used_when_it_is_true(string value, bool expected)
    {
        var config = GroupConfigLoader.Parse($$"""
            { "groups": [ { "id": "g", "items": [ { "appId": "a", "Admin": {{value}} }, { "path": "b", "admin": {{value}} } ] } ] }
            """);

        Assert.Empty(config.Errors);
        Assert.Equal([expected, expected], Assert.Single(config.Groups).Items.Select(i => i.IsAdmin));
    }

    [Theory]
    [InlineData("{\n  \"groups\": [\n    { \"id\": \"dev\" \"name\": \"x\" }\n] }", 3, 19)]
    [InlineData("{\r\n{ \"groups\": [] }", 2, 1)]
    [InlineData("{ \"name\": \"開發\" x }", 1, 16)]
    [InlineData("", 1, 1)]
    public void Syntax_error_reports_line_and_character(string json, int line, int column)
    {
        var config = GroupConfigLoader.Parse(json);

        Assert.Empty(config.Groups);
        Assert.Equal([$"groups.json 第 {line} 行第 {column} 個字附近的格式有誤。"], config.Errors);
    }

    [Theory]
    [InlineData("{}")]
    [InlineData("[]")]
    [InlineData("null")]
    [InlineData("""{ "groups": 5 }""")]
    public void Missing_groups_list_is_reported(string json)
    {
        var config = GroupConfigLoader.Parse(json);

        Assert.Empty(config.Groups);
        Assert.Equal(["groups.json 裡沒有 groups 清單。"], config.Errors);
    }

    [Theory]
    [InlineData("\"Dev\"", "Dev")]
    [InlineData("\"a b\"", "a b")]
    [InlineData("\"dev\\n\"", "dev\n")]
    [InlineData("\"\"", "")]
    [InlineData("5", "5")]
    [InlineData("null", "")]
    [InlineData("\"\\ud800\"", "")]
    [InlineData("\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")]
    public void Bad_id_is_reported_and_other_groups_survive(string idJson, string shown)
    {
        var config = GroupConfigLoader.Parse(
            $$"""{ "groups": [ {{GoodGroup}}, { "id": {{idJson}}, "items": [ { "appId": "x" } ] } ] }""");

        Assert.Equal(["ok"], config.Groups.Select(g => g.Id));
        Assert.Equal([$"第 2 個群組的 id「{shown}」不能用，只能是小寫英數字和連字號，最多 32 個字。"], config.Errors);
    }

    [Fact]
    public void Id_of_32_characters_is_accepted()
    {
        var id = new string('a', 32);
        var config = GroupConfigLoader.Parse($$"""{ "groups": [ { "id": "{{id}}", "items": [ { "appId": "x" } ] } ] }""");

        Assert.Empty(config.Errors);
        Assert.Equal([id], config.Groups.Select(g => g.Id));
    }

    [Fact]
    public void Duplicate_id_keeps_the_first_group()
    {
        var config = GroupConfigLoader.Parse(
            $$"""{ "groups": [ {{GoodGroup}}, { "id": "ok", "name": "第二個", "items": [ { "appId": "b" } ] } ] }""");

        Assert.Equal(["好的"], config.Groups.Select(g => g.Name));
        Assert.Equal(["群組 id「ok」重複了，只會使用第一個。"], config.Errors);
    }

    [Fact]
    public void Missing_group_name_uses_id_without_error()
    {
        var config = GroupConfigLoader.Parse("""{ "groups": [ { "id": "dev", "items": [ { "appId": "x" } ] } ] }""");

        Assert.Empty(config.Errors);
        Assert.Equal("dev", Assert.Single(config.Groups).Name);
    }

    [Fact]
    public void Item_without_target_is_skipped_and_named()
    {
        var config = GroupConfigLoader.Parse("""
            { "groups": [ { "id": "dev", "name": "開發", "items": [
              { "name": "A", "appId": "a" }, { "name": "壞的" }, { "appId": " " }, 7 ] } ] }
            """);

        Assert.Equal([new PopItem("A", "a", null)], Assert.Single(config.Groups).Items);
        Assert.Equal(
            [
                "群組「開發」的「壞的」沒有填 appId 或 path。",
                "群組「開發」的「第 3 個項目」沒有填 appId 或 path。",
                "群組「開發」的「第 4 個項目」沒有填 appId 或 path。",
            ],
            config.Errors);
    }

    [Theory]
    [InlineData("")]
    [InlineData(""", "items": [ { "name": "x" } ]""", "群組「空的」的「x」沒有填 appId 或 path。")]
    [InlineData(""", "items": "x" """)]
    public void Group_without_usable_items_is_left_out(string items, params string[] itemErrors)
    {
        var config = GroupConfigLoader.Parse(
            $$"""{ "groups": [ { "id": "empty", "name": "空的"{{items}} }, {{GoodGroup}} ] }""");

        Assert.Equal(["ok"], config.Groups.Select(g => g.Id));
        Assert.Empty(config.EmptyGroups);
        Assert.Equal([.. itemErrors, "群組「空的」裡沒有可以用的 App。"], config.Errors);
    }

    [Fact]
    public void Group_with_an_empty_list_is_not_an_error_but_cannot_be_opened()
    {
        var config = GroupConfigLoader.Parse(
            $$"""{ "groups": [ { "id": "empty", "name": "空的", "items": [] }, {{GoodGroup}}, { "id": "bare", "items": [] } ] }""");

        Assert.Empty(config.Errors);
        Assert.Equal(["ok"], config.Groups.Select(g => g.Id));
        Assert.Equal([("empty", "空的", 0), ("bare", "bare", 0)], config.EmptyGroups.Select(g => (g.Id, g.Name, g.Items.Count)));
    }

    [Fact]
    public void Twelve_items_fit_and_the_thirteenth_is_dropped()
    {
        var full = GroupConfigLoader.Parse($$"""{ "groups": [ { "id": "g", "name": "滿", "items": [ {{Items(12)}} ] } ] }""");
        Assert.Empty(full.Errors);
        Assert.Equal(12, Assert.Single(full.Groups).Items.Count);

        var over = GroupConfigLoader.Parse($$"""{ "groups": [ { "id": "g", "name": "滿", "items": [ {{Items(13)}} ] } ] }""");
        Assert.Equal(["群組「滿」最多放 12 個 App，後面的不會顯示。"], over.Errors);
        Assert.Equal(Enumerable.Range(1, 12).Select(i => $"App{i}"), Assert.Single(over.Groups).Items.Select(i => i.Name));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Load_reads_utf8_with_or_without_bom(bool bom)
    {
        using var temp = new TempFolder();
        var path = temp.File("groups.json");
        File.WriteAllText(path, $$"""{ "groups": [ {{GoodGroup}} ] }""", new UTF8Encoding(bom));

        var config = GroupConfigLoader.Load(path);

        Assert.Empty(config.Errors);
        Assert.Equal(["好的"], config.Groups.Select(g => g.Name));
    }

    [Fact]
    public void Parse_accepts_leading_bom()
    {
        var config = GroupConfigLoader.Parse($$"""{{'\uFEFF'}}{ "groups": [ {{GoodGroup}} ] }""");

        Assert.Empty(config.Errors);
        Assert.Equal(["ok"], config.Groups.Select(g => g.Id));
    }

    [Fact]
    public void Load_reports_missing_file()
    {
        using var temp = new TempFolder();

        var config = GroupConfigLoader.Load(temp.File("groups.json"));

        Assert.Empty(config.Groups);
        Assert.StartsWith("讀不到 groups.json：", Assert.Single(config.Errors));
    }
}
