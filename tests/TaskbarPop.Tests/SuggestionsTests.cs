using TaskbarPop.Core;

namespace TaskbarPop.Tests;

public class SuggestionsTests
{
    private static readonly PopItem Terminal = new("終端機", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", null);

    private static PopItem App(string name) => new(name, $"id of {name}", null);

    /// <summary>每個建議一行：id、名稱、有沒有勾選、App。</summary>
    private static string[] Suggest(params IEnumerable<PopItem> installed) =>
        [.. Suggestions.For([.. installed], Texts.Current)
            .Select(s => $"{s.Group.Id} {s.Group.Name} {(s.IsChosen ? "勾選" : "不勾選")}：{string.Join("、", s.Group.Items.Select(i => i.Name))}")];

    [Fact]
    public void Common_app_names_give_exactly_these_groups()
    {
        // 開始功能表常見的名稱，照名稱排序；包括名稱很像但不該選的。
        string[] names =
        [
            "Blend for Visual Studio", "Blender 5.3", "Brave", "Canva", "Docker Desktop", "Excel", "Firefox",
            "Firefox Private Browsing", "GOG GALAXY", "Google Chrome", "Microsoft Edge", "Microsoft Store", "Microsoft Teams",
            "Navicat Premium Lite 18", "Notepad++", "OneNote", "Slack", "Spotify", "Steam", "Steam Support Center",
            "Uninstall Telegram", "Visual Studio", "Visual Studio Code", "Visual Studio Installer", "VLC media player",
            "Windows Media Player Legacy", "Windows PowerShell", "Word", "小畫家", "移除LINE", "記事本", "檔案總管",
        ];

        Assert.Equal(
            [
                "browser 瀏覽器 勾選：Google Chrome、Microsoft Edge、Firefox、Brave",
                "chat 通訊 勾選：Slack、Microsoft Teams",
                "work 工作 勾選：Word、Excel、OneNote",
                "media 影音 勾選：Spotify、VLC media player",
                "games 遊戲 勾選：Steam、GOG GALAXY",
                "dev 開發 勾選：Visual Studio Code、終端機、Visual Studio、Docker Desktop、Navicat Premium Lite 18、Notepad++",
                "ai-design AI 與設計 勾選：Canva、Blender 5.3",
            ],
            Suggest([.. names.Select(App), Terminal]));
    }

    [Fact]
    public void Apps_keep_their_installed_name_and_id()
    {
        var suggestion = Assert.Single(Suggestions.For([Terminal, App("Navicat Premium Lite 18")], Texts.Current));

        Assert.Equal([Terminal, new PopItem("Navicat Premium Lite 18", "id of Navicat Premium Lite 18", null)], suggestion.Group.Items);
    }

    [Theory]
    [InlineData("browser", "Chrome")]
    [InlineData("browser", "MSEdge")]
    [InlineData("chat", "Telegram.TelegramDesktop")]
    [InlineData("dev", "Microsoft.VisualStudioCode")]
    [InlineData("dev", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App")]
    [InlineData("dev", "microsoft.windowsterminal_8WEKYB3D8BBWE!app")]
    [InlineData("ai-design", "Claude_pzs8sxrjxfjjc!Claude")]
    [InlineData("ai-design", "OpenAI.Codex_2p2nqsd0c76g0!App")]
    [InlineData("ai-design", "com.google.gemini.windows")]
    [InlineData("ai-design", "Facebook.Muse_8xx8rvfyw5nnt!App")]
    [InlineData("ai-design", "com.squirrel.Figma.Figma")]
    [InlineData("ai-design", "electron.app.Pen")]
    public void Apps_with_a_known_id_are_found_under_any_name(string group, string appId)
    {
        var app = new PopItem("ターミナル", appId, null);

        var suggestion = Assert.Single(Suggestions.For([app], Texts.Current));

        Assert.Equal(group, suggestion.Group.Id);
        Assert.Equal([app], suggestion.Group.Items);
    }

    [Fact]
    public void One_app_is_listed_but_not_chosen()
    {
        Assert.Equal(["chat 通訊 不勾選：LINE"], Suggest(App("LINE")));
        Assert.Equal(["chat 通訊 勾選：LINE、Discord"], Suggest(App("Discord"), App("LINE")));
    }

    [Fact]
    public void Nothing_is_suggested_without_known_apps() => Assert.Equal([], Suggest(App("記事本")));

    [Fact]
    public void Only_the_first_twelve_of_thirteen_are_taken()
    {
        string[] names =
        [
            "Claude", "ChatGPT", "Gemini", "Muse", "Figma", "Pen", "Canva", "Adobe Photoshop 2026", "Blender 5.3",
            "Perplexity", "LM Studio", "Ollama", "Adobe Illustrator 2026",
        ];

        Assert.Equal([$"ai-design AI 與設計 勾選：{string.Join("、", names[..12])}"], Suggest(names.Reverse().Select(App)));
        Assert.Equal([$"ai-design AI 與設計 勾選：{string.Join("、", names[1..])}"], Suggest(names[1..].Select(App)));
    }

    /// <summary>每個類別先是主要的 App，「|」後面是多加的；裝了全部時只留 12 個，主要的一個都不能少。</summary>
    [Theory]
    [InlineData("browser", "Google Chrome、Microsoft Edge、Firefox、Brave、Opera、Vivaldi|Opera GX、Arc、Zen、LibreWolf、Tor Browser、Chromium")]
    [InlineData("chat", "LINE、Discord、Telegram、WhatsApp、Slack、Microsoft Teams、Zoom Workplace、Messenger|Signal、WeChat、KakaoTalk、Viber")]
    [InlineData("work", "Word、Excel、PowerPoint、Outlook、Outlook (classic)、OneNote、Notion、Obsidian、Adobe Acrobat|Evernote、Todoist、Trello、Thunderbird")]
    [InlineData("media", "Spotify、OBS Studio、VLC media player、iTunes、YouTube Music|Apple Music、KKBOX、foobar2000、Netflix、Plex、Audacity、DaVinci Resolve")]
    [InlineData("games", "Steam、Epic Games Launcher、Battle.net、Ubisoft Connect、EA|GOG GALAXY、Rockstar Games Launcher、Minecraft Launcher、Roblox Player、Playnite")]
    [InlineData("dev", "Visual Studio Code、終端機、Visual Studio、Cursor、GitHub Desktop、Docker Desktop、Sourcetree、Navicat Premium、Navicat Premium Lite、Notepad++|Windsurf、Android Studio、IntelliJ IDEA、PyCharm、WebStorm、JetBrains Rider、Sublime Text、Postman、DBeaver、Navicat for MySQL、Navicat for PostgreSQL")]
    [InlineData("ai-design", "Claude、ChatGPT、Gemini、Muse、Figma、Pen、Canva、Adobe Photoshop、Blender|Perplexity、LM Studio、Ollama、Adobe Illustrator、Adobe InDesign、GIMP、Inkscape、Krita")]
    public void Main_apps_come_first_and_are_never_pushed_out(string id, string apps)
    {
        var main = apps.Split('|')[0].Split('、');
        var all = apps.Split('、', '|');

        IEnumerable<string> Found(IEnumerable<string> names)
        {
            var suggestion = Assert.Single(Suggestions.For([.. names.Select(n => n == Terminal.Name ? Terminal : App(n))], Texts.Current));
            Assert.Equal(id, suggestion.Group.Id);
            return suggestion.Group.Items.Select(i => i.Name);
        }

        Assert.Equal(main, Found(main.Reverse()));
        Assert.Equal(all.Take(12), Found(all.Reverse()));
        // 前面有空位時，多加的每一個都找得到。
        Assert.Equal(all[main.Length..], Found(all[main.Length..].Reverse()));
    }

    [Fact]
    public void Both_kinds_of_outlook_and_navicat_are_listed()
    {
        Assert.Equal(["work 工作 勾選：Outlook、Outlook (classic)"], Suggest(App("Outlook (classic)"), App("Outlook")));
        Assert.Equal(
            ["dev 開發 勾選：Navicat Premium 17、Navicat Premium Lite 18"],
            Suggest(App("Navicat Premium Lite 17"), App("Navicat Premium Lite 18"), App("Navicat Premium 17")));
    }

    [Theory]
    [InlineData("Blender 5.3", "Blender 4.2", "Blender 5.3")]
    [InlineData("Blender 5.10", "Blender 5.10", "Blender 5.9")]
    [InlineData("Blender", "Blender", "Blender 5.3")]
    [InlineData("Visual Studio 2026", "Visual Studio 2022", "Visual Studio 2026")]
    public void Only_the_unversioned_or_newest_app_is_taken(string expected, params string[] installed)
    {
        Assert.Equal([expected], Suggestions.For([.. installed.Select(App)], Texts.Current).Single().Group.Items.Select(i => i.Name));
        Assert.Equal([expected], Suggestions.For([.. installed.Reverse().Select(App)], Texts.Current).Single().Group.Items.Select(i => i.Name));
    }

    [Theory]
    [InlineData("Blender Manual")]
    [InlineData("Blender 5.3 Manual")]
    [InlineData("Blender5")]
    [InlineData("Blender ")]
    [InlineData("Uninstall Blender 5.3")]
    public void Similar_names_are_not_the_app(string name) => Assert.Equal([], Suggest(App(name)));

    [Fact]
    public void Groups_are_named_in_the_given_language() =>
        Assert.Equal(
            ["Browsers", "Chat", "Work", "Media", "Games", "Development", "AI & Design"],
            Suggestions.For(
                [App("Firefox"), App("LINE"), App("Notion"), App("Spotify"), App("Steam"), Terminal, App("Claude")],
                Languages.TextsFor(LanguageChoice.En)).Select(s => s.Group.Name));
}
