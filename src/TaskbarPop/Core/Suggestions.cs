namespace TaskbarPop.Core;

/// <param name="IsChosen">預設要不要勾選。</param>
internal sealed record Suggestion(PopGroup Group, bool IsChosen);

/// <summary>依電腦上裝了什麼建議群組。清單與規則寫在 docs/spec.md 的「建議的群組」。</summary>
internal static class Suggestions
{
    /// <summary>只有一個 App 時收成群組沒有意義，列出來但不勾選。</summary>
    private const int EnoughToChoose = 2;

    /// <summary>
    /// 照這個順序列出，放不下時留前面的，所以每個類別先是主要的 App，空一行之後才是多加的。
    /// 名稱（後面可以多一個版本號）或 appId 有一個相同就算。
    /// </summary>
    private static readonly (string Id, Func<Texts, string> Name, Known[] Apps)[] Categories =
    [
        ("browser", t => t.BrowserGroup,
        [
            new("Google Chrome") { AppId = "Chrome" }, new("Microsoft Edge") { AppId = "MSEdge" }, new("Firefox"), new("Brave"),
            new("Opera", "Opera Browser"), new("Vivaldi"),

            new("Opera GX", "Opera GX Browser"), new("Arc"), new("Zen", "Zen Browser"), new("LibreWolf"), new("Tor Browser"),
            new("Chromium"),
        ]),
        ("chat", t => t.ChatGroup,
        [
            new("LINE"), new("Discord"), new("Telegram", "Telegram Desktop") { AppId = "Telegram.TelegramDesktop" },
            new("WhatsApp"), new("Slack"), new("Microsoft Teams"), new("Zoom Workplace", "Zoom"), new("Messenger"),

            new("Signal"), new("WeChat"), new("KakaoTalk"), new("Viber"),
        ]),
        ("work", t => t.WorkGroup,
        [
            new("Word"), new("Excel"), new("PowerPoint"), new("Outlook"), new("Outlook (classic)"), new("OneNote"),
            new("Notion"), new("Obsidian"), new("Adobe Acrobat"),

            new("Evernote"), new("Todoist"), new("Trello"), new("Thunderbird"),
        ]),
        ("media", t => t.MediaGroup,
        [
            new("Spotify"), new("OBS Studio"), new("VLC media player"), new("iTunes"), new("YouTube Music"),

            new("Apple Music"), new("KKBOX"), new("foobar2000"), new("Netflix"), new("Plex"), new("Audacity"), new("DaVinci Resolve"),
        ]),
        ("games", t => t.GamesGroup,
        [
            new("Steam"), new("Epic Games Launcher"), new("Battle.net"), new("Ubisoft Connect"), new("EA"),

            new("GOG GALAXY"), new("Rockstar Games Launcher"), new("Minecraft Launcher"), new("Roblox Player"), new("Playnite"),
        ]),
        ("dev", t => t.DevelopmentGroup,
        [
            new("Visual Studio Code") { AppId = "Microsoft.VisualStudioCode" },
            // 名稱跟著 Windows 的語言，只能認 appId。
            new() { AppId = "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App" },
            new("Visual Studio"), new("Cursor"), new("GitHub Desktop"), new("Docker Desktop"), new("Sourcetree"),
            new("Navicat Premium"), new("Navicat Premium Lite"), new("Notepad++"),

            new("Windsurf"), new("Android Studio"), new("IntelliJ IDEA", "IntelliJ IDEA Community Edition"),
            new("PyCharm", "PyCharm Community Edition"), new("WebStorm"), new("JetBrains Rider"), new("Sublime Text"),
            new("Postman"), new("DBeaver"), new("Navicat for MySQL"), new("Navicat for PostgreSQL"),
        ]),
        ("ai-design", t => t.AiDesignGroup,
        [
            new("Claude") { AppId = "Claude_pzs8sxrjxfjjc!Claude" }, new("ChatGPT") { AppId = "OpenAI.Codex_2p2nqsd0c76g0!App" },
            new("Gemini") { AppId = "com.google.gemini.windows" }, new("Muse") { AppId = "Facebook.Muse_8xx8rvfyw5nnt!App" },
            new("Figma") { AppId = "com.squirrel.Figma.Figma" }, new("Pen") { AppId = "electron.app.Pen" }, new("Canva"),
            new("Adobe Photoshop"), new("Blender"),

            new("Perplexity"), new("LM Studio"), new("Ollama"), new("Adobe Illustrator"), new("Adobe InDesign"), new("GIMP"),
            new("Inkscape"), new("Krita"),
        ]),
    ];

    /// <summary>一個 App 都沒有的類別不列；類別名稱用 texts 的語言，App 用電腦上的名稱。</summary>
    public static IReadOnlyList<Suggestion> For(IReadOnlyList<PopItem> installed, Texts texts) =>
    [
        .. Categories
            .Select(c => new PopGroup(c.Id, c.Name(texts),
                [.. c.Apps.Select(known => known.BestIn(installed)).OfType<PopItem>().Take(GroupConfigLoader.MaxItems)]))
            .Where(group => group.Items.Count > 0)
            .Select(group => new Suggestion(group, group.Items.Count >= EnoughToChoose)),
    ];

    /// <summary>一個 App 的各種名稱；裝了好幾個版本時只取一個：沒有版本號的優先，再來是最新的。</summary>
    private sealed class Known(params string[] names)
    {
        /// <summary>比任何版本號都大，排序時才會在最前面。</summary>
        private static readonly Version Unversioned = new(int.MaxValue, int.MaxValue);

        public string? AppId { get; init; }

        public PopItem? BestIn(IReadOnlyList<PopItem> installed) => installed
            .Select(app => (App: app, Version: VersionOf(app)))
            .Where(match => match.Version is not null)
            .OrderByDescending(match => match.Version)
            .Select(match => match.App)
            .FirstOrDefault();

        /// <summary>不是這個 App 時回 null。</summary>
        private Version? VersionOf(PopItem app) =>
            AppId is not null && string.Equals(app.AppId, AppId, StringComparison.OrdinalIgnoreCase)
                ? Unversioned
                : names.Select(name => VersionAfter(name, app.Name)).FirstOrDefault(version => version is not null);

        private static Version? VersionAfter(string known, string name)
        {
            if (!name.StartsWith(known, StringComparison.OrdinalIgnoreCase))
                return null;
            var rest = name[known.Length..];
            if (rest.Length == 0)
                return Unversioned;
            if (rest[0] != ' ' || rest.Skip(1).Any(c => !char.IsAsciiDigit(c) && c != '.'))
                return null;
            // Version 至少要兩段，只寫「18」時補成 18.0。
            return Version.TryParse(rest.Contains('.') ? rest[1..] : $"{rest[1..]}.0", out var version) ? version : null;
        }
    }
}
