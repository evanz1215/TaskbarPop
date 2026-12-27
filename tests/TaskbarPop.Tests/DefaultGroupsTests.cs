using TaskbarPop.Core;
using TaskbarPop.Host;

namespace TaskbarPop.Tests;

public class DefaultGroupsTests
{
    private static readonly PopItem Chrome = new("Google Chrome", "Chrome", null);
    private static readonly PopItem Edge = new("Microsoft Edge", "MSEdge", null);
    private static readonly PopItem Line = new("LINE", "NAVER.WIN32_LINEwin8_8ptj331gd3tyt!LINE", null);
    private static readonly PopItem VsCode = new("Visual Studio Code", "Microsoft.VisualStudioCode", null);
    private static readonly PopItem Notepad =
        new("Notepad++", @"{6D809377-6AF0-444B-8957-A3773F02200E}\Notepad++\notepad++.exe", null);

    [Fact]
    public void Suggestions_become_groups_with_the_installed_names()
    {
        var config = GroupConfigLoader.Parse(DefaultGroups.ToJson([Notepad, Edge, VsCode, Chrome]));

        Assert.Empty(config.Errors);
        Assert.Equal([("browser", "瀏覽器"), ("dev", "開發")], config.Groups.Select(g => (g.Id, g.Name)));
        Assert.Equal([Chrome, Edge], config.Groups[0].Items);
        Assert.Equal([VsCode, Notepad], config.Groups[1].Items);
    }

    [Fact]
    public void Suggestions_with_a_single_app_are_written_too()
    {
        var config = GroupConfigLoader.Parse(DefaultGroups.ToJson([Line, Chrome, Edge]));

        Assert.Empty(config.Errors);
        Assert.Equal(["browser", "chat"], config.Groups.Select(g => g.Id));
        Assert.Equal([Chrome, Edge], config.Groups[0].Items);
        Assert.Equal([Line], config.Groups[1].Items);
    }

    [Fact]
    public void No_apps_at_all_still_gives_a_valid_file()
    {
        var config = GroupConfigLoader.Parse(DefaultGroups.ToJson([]));

        Assert.Empty(config.Groups);
        Assert.Empty(config.Errors);
    }

    [Fact]
    public void The_file_has_one_app_on_each_line()
    {
        Assert.Equal(
            """
            {
              "groups": [
                {
                  "id": "browser",
                  "name": "瀏覽器",
                  "items": [
                    { "name": "Google Chrome", "appId": "Chrome" },
                    { "name": "Microsoft Edge", "appId": "MSEdge" }
                  ]
                }
              ]
            }

            """.ReplaceLineEndings("\n"),
            DefaultGroups.ToJson([Chrome, Edge]));
        Assert.Equal("{\n  \"groups\": []\n}\n", DefaultGroups.ToJson([]));
    }

    [Fact]
    public void Existing_file_is_never_overwritten()
    {
        using var temp = new TempFolder();
        var path = Path.Combine(temp.Path, "home", "groups.json");

        Assert.True(DefaultGroups.WriteIfMissing(path, () => [Chrome, Edge]));
        Assert.Contains("\"name\": \"瀏覽器\"", File.ReadAllText(path));

        File.WriteAllText(path, "mine");
        Assert.False(DefaultGroups.WriteIfMissing(path, () => throw new InvalidOperationException("已經有檔案時不用列出 App")));
        Assert.Equal("mine", File.ReadAllText(path));
    }

    [Fact]
    public void Nothing_is_written_when_the_apps_cannot_be_listed()
    {
        using var temp = new TempFolder();
        var path = Path.Combine(temp.Path, "groups.json");

        Assert.Throws<IOException>(() => DefaultGroups.WriteIfMissing(path, () => throw new IOException()));

        Assert.False(File.Exists(path));
    }
}
