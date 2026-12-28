using System.Collections.Concurrent;
using System.Globalization;
using System.Runtime.ExceptionServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.Shell;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

/// <summary>決定語言，以及換語言之後的選單、訊息、捷徑與第一次安裝。</summary>
[Collection(TestLanguage.Collection)]
public sealed class LanguageTests : IDisposable
{
    private const string Chinese = "繁體中文";
    private const string English = "English";
    private const string Simplified = "简体中文";

    private readonly TempFolder _temp = new();
    private readonly TestHome _home;
    private readonly TestLanguage _language = new();

    public LanguageTests() => _home = new TestHome(_temp);

    public void Dispose()
    {
        _language.Dispose();
        _home.Dispose();
        _temp.Dispose();
    }

    private static void Save(string language) => File.WriteAllText(AppPaths.SettingsFile, $$"""{ "language": "{{language}}" }""");

    /* ---------- 決定語言 ---------- */

    [Theory]
    [InlineData("zh-TW", Chinese)]
    [InlineData("zh-HK", Chinese)]
    [InlineData("zh-MO", Chinese)]
    [InlineData("zh-Hant-CN", Chinese)]
    [InlineData("zh-CN", Simplified)]
    [InlineData("zh-SG", Simplified)]
    [InlineData("zh-Hans-HK", Simplified)]
    [InlineData("zh", Simplified)]
    [InlineData("zh-MY", Simplified)]
    [InlineData("ja-JP", "日本語")]
    [InlineData("ko-KR", "한국어")]
    [InlineData("es-ES", "Español")]
    [InlineData("es-MX", "Español")]
    [InlineData("pt-BR", "Português (Brasil)")]
    [InlineData("pt-PT", "Português (Brasil)")]
    [InlineData("fr-FR", "Français")]
    [InlineData("fr-CA", "Français")]
    [InlineData("de-DE", "Deutsch")]
    [InlineData("de-AT", "Deutsch")]
    [InlineData("en-US", English)]
    [InlineData("it-IT", English)]
    [InlineData("ru-RU", English)]
    public void Without_settings_the_language_follows_windows(string culture, string expected)
    {
        CultureInfo.CurrentUICulture = CultureInfo.GetCultureInfo(culture);
        Assert.False(File.Exists(AppPaths.SettingsFile));

        Assert.Equal(expected, Texts.Current.OwnName);
        Assert.Equal(expected, Texts.Reload().OwnName);
    }

    [Theory]
    [InlineData("""{ "language": "system" }""", "en-US", English)]
    [InlineData("""{ "language": "system" }""", "zh-TW", Chinese)]
    [InlineData("""{ "language": "zh-Hant" }""", "en-US", Chinese)]
    [InlineData("""{ "language": "en" }""", "zh-TW", English)]
    [InlineData("""{ "language": "zh-Hans" }""", "zh-TW", Simplified)]
    [InlineData("""{ "language": "ja" }""", "zh-TW", "日本語")]
    [InlineData("""{ "language": "ko" }""", "zh-TW", "한국어")]
    [InlineData("""{ "language": "es" }""", "zh-TW", "Español")]
    [InlineData("""{ "language": "pt-BR" }""", "zh-TW", "Português (Brasil)")]
    [InlineData("""{ "language": "fr" }""", "zh-TW", "Français")]
    [InlineData("""{ "language": "de" }""", "zh-TW", "Deutsch")]
    [InlineData("""{ "language": "zh" }""", "en-US", English)]
    [InlineData("""{ "language": "pt" }""", "en-US", English)]
    [InlineData("""{ "language": "JA" }""", "en-US", English)]
    [InlineData("""{ "style": "fan" }""", "en-US", English)]
    [InlineData("""{ "language": "xx" }""", "zh-TW", Chinese)]
    [InlineData("""{ "language": 5 }""", "en-US", English)]
    public void Chosen_language_wins_and_anything_else_follows_windows(string settings, string culture, string expected)
    {
        CultureInfo.CurrentUICulture = CultureInfo.GetCultureInfo(culture);
        File.WriteAllText(AppPaths.SettingsFile, settings);

        Assert.Equal(expected, Texts.Current.OwnName);
    }

    [Fact]
    public void Language_changes_only_when_the_settings_are_read_again()
    {
        Save("en");
        Assert.Equal(English, Texts.Current.OwnName);

        Save("zh-Hant");
        Assert.Equal(English, Texts.Current.OwnName);
        Assert.Equal(Chinese, Texts.Reload().OwnName);
        Assert.Equal(Chinese, Texts.Current.OwnName);
    }

    [Fact]
    public void Language_stays_while_the_settings_cannot_be_read()
    {
        CultureInfo.CurrentUICulture = CultureInfo.GetCultureInfo("zh-TW");
        Save("en");
        Assert.Equal(English, Texts.Reload().OwnName);

        using (new HeldFile(AppPaths.SettingsFile, FileShare.None))
            Assert.Equal(English, Texts.Reload().OwnName);

        File.Delete(AppPaths.SettingsFile);
        Assert.Equal(Chinese, Texts.Reload().OwnName);
    }

    /* ---------- 選單與訊息 ---------- */

    private static string[] Headers(ContextMenu menu) => [.. menu.Items.OfType<MenuItem>().Select(i => (string)i.Header)];

    [Fact]
    public void Menus_use_the_new_language_the_next_time_they_open() => Sta.Run(() =>
    {
        Save("zh-Hant");
        var theme = new PopTheme(false, Colors.Blue);
        // 群組的選單在展開時就建好了，之後才換語言。
        var menu = PopMenu.Create(PopStyle.Fan, theme, _ => { }, () => { });
        Assert.Equal(["圓形底", "扇形底板", "只有圖示", "設定…"], Headers(menu));
        Assert.Equal(["設定…", "結束"], Headers(PopMenu.CreateForTray(theme, () => { }, () => { })));

        Save("en");
        menu.RaiseEvent(new RoutedEventArgs(ContextMenu.OpenedEvent));

        Assert.Equal(["Circles", "Arc", "Icons only", "Settings…"], Headers(menu));
        Assert.Equal(["Settings…", "Exit"], Headers(PopMenu.CreateForTray(theme, () => { }, () => { })));

        // 語言在選單打開後才更新，那時「開新視窗」已經放進去了。
        menu.OfferNewWindow(() => { });
        Save("de");
        menu.RaiseEvent(new RoutedEventArgs(ContextMenu.OpenedEvent));
        Assert.Equal(["Neues Fenster öffnen", "Kreise", "Bogen", "Nur Symbole", "Einstellungen…"], Headers(menu));
        Assert.Equal("Umschalt + Klick", menu.NewWindow.InputGestureText);
        Assert.Equal("Umschalt + Klick", AutomationProperties.GetAcceleratorKey(menu.NewWindow));
    });

    /// <summary>WCAG 的對比，一般文字至少要 4.5。</summary>
    private static double Contrast(Color a, Color b)
    {
        static double Light(Color c) => 0.2126 * c.ScR + 0.7152 * c.ScG + 0.0722 * c.ScB;
        var (x, y) = (Light(a), Light(b));
        return (Math.Max(x, y) + 0.05) / (Math.Min(x, y) + 0.05);
    }

    /// <summary>環境變數 TASKBARPOP_SCREENS 是資料夾時，順便存成圖給人看。</summary>
    private static void SaveImage(string name, FrameworkElement element)
    {
        if (Environment.GetEnvironmentVariable("TASKBARPOP_SCREENS") is not { Length: > 0 } folder)
            return;
        const int Scale = 2;
        var image = new RenderTargetBitmap(
            (int)Math.Ceiling(element.ActualWidth * Scale), (int)Math.Ceiling(element.ActualHeight * Scale), 96 * Scale, 96 * Scale,
            PixelFormats.Pbgra32);
        image.Render(element);
        Directory.CreateDirectory(folder);
        using var file = File.Create(Path.Combine(folder, $"{name}.png"));
        new PngBitmapEncoder { Frames = { BitmapFrame.Create(image) } }.Save(file);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Keys_are_on_the_right_and_readable_in_every_language(bool light) => Sta.Run(() =>
    {
        var theme = new PopTheme(light, Colors.Blue);
        foreach (var (choice, texts) in Languages.All)
        {
            Save(Languages.ValueOf(choice));
            Texts.Reload();
            var menu = PopMenu.Create(PopStyle.Fan, theme, _ => { }, () => { });
            menu.OfferNewWindow(() => { });
            menu.OfferAdmin(false, () => { }, _ => { });
            menu.Measure(new Size(1000, 1000));
            menu.Arrange(new Rect(menu.DesiredSize));
            menu.UpdateLayout();
            SaveImage($"menu-{Languages.ValueOf(choice)}-{(light ? "light" : "dark")}", menu);

            Assert.Equal((texts.RunAsAdmin, texts.AlwaysRunAsAdmin), ((string)menu.AsAdmin.Header, (string)menu.AlwaysAsAdmin.Header));
            var row = menu.NewWindow;
            Rect In(FrameworkElement part) => part.TransformToAncestor(row).TransformBounds(new Rect(part.RenderSize));
            var keys = (TextBlock)row.Template.FindName("Keys", row);
            var name = SettingsScreen.All<ContentPresenter>(row).Single();
            Assert.Equal((texts.OpenNewWindow, texts.OpenNewWindowKeys), ((string)name.Content, keys.Text));
            // 選單夠寬，兩段文字都完整，中間至少隔 24，按鍵文字右邊只剩留白 20。
            Assert.True(In(keys).Left - In(name).Right >= 23.99, $"{choice} 的名稱與按鍵文字太近");
            Assert.Equal(row.ActualWidth - 20, In(keys).Right, 0.01);
            Assert.True(keys.RenderSize.Width >= keys.DesiredSize.Width - 24.01, $"{choice} 的按鍵文字被切掉");

            var ink = ((SolidColorBrush)keys.Foreground).Color;
            Assert.Equal(theme.Palette.Text, ink);
            foreach (var back in new[] { theme.Palette.Plate, theme.Palette.Hover })
            {
                byte Mix(byte over, byte under) => (byte)(over * keys.Opacity + under * (1 - keys.Opacity));
                var seen = Color.FromRgb(Mix(ink.R, back.R), Mix(ink.G, back.G), Mix(ink.B, back.B));
                Assert.InRange(Contrast(seen, back), 4.5, 21);
            }
        }
    });

    [Fact]
    public void Missing_group_is_reported_in_the_new_language_together_with_the_errors()
    {
        Save("zh-Hant");
        File.WriteAllText(AppPaths.GroupsFile, "{ \"groups\": [");
        var store = new GroupStore(AppPaths.GroupsFile);
        store.Refresh();
        Assert.Equal("找不到群組「gone」。\ngroups.json 第 1 行第 14 個字附近的格式有誤。", store.NotFound("gone"));

        Save("en");
        Assert.Equal("Group “gone” wasn’t found.\ngroups.json has a format error near line 1, character 14.", store.NotFound("gone"));

        File.WriteAllText(AppPaths.GroupsFile, """{ "groups": [] }""");
        store.Refresh();
        Assert.Equal("Group “gone” wasn’t found.", store.NotFound("gone"));
    }

    [Fact]
    public void Same_errors_are_shown_once_whatever_the_language()
    {
        Save("zh-Hant");
        const string Groups = """{ "groups": [ { "id": "dev", "items": [ { "appId": "x" } ] }, { "id": "Bad" } ] }""";
        File.WriteAllText(AppPaths.GroupsFile, Groups);
        var store = new GroupStore(AppPaths.GroupsFile);
        Assert.True(store.Refresh());

        // 讀檔之後、顯示之前換了語言。
        Save("en");
        Assert.Equal(
            "Group 2 has an invalid id “Bad”. Use only lowercase letters, digits and hyphens, up to 32 characters.", store.TakeErrors());

        Save("zh-Hant");
        Assert.False(store.Refresh());
        Assert.Null(store.TakeErrors());

        File.WriteAllText(AppPaths.GroupsFile, Groups + "\n");
        Assert.True(store.Refresh());
        Assert.Equal("第 2 個群組的 id「Bad」不能用，只能是小寫英數字和連字號，最多 32 個字。", store.TakeErrors());
        Assert.Null(store.TakeErrors());
    }

    [Fact]
    public void Background_failures_are_reported_in_the_new_language()
    {
        Save("zh-Hant");
        Assert.Equal(Chinese, Texts.Current.OwnName);
        Save("en");

        var result = AppLauncher.ResultFor(new PopItem("記事本", null, "a.exe"), new IOException("reason"));

        Assert.Equal(new LaunchResult(LaunchOutcome.Failed, "Couldn’t open “記事本”: reason"), result);
    }

    [Fact]
    public void Style_that_cannot_be_saved_is_reported_in_the_current_language() => Sta.Run(() =>
    {
        Save("en");
        Assert.Equal(English, Texts.Current.OwnName);
        var messages = new List<string>();
        using (new HeldFile(AppPaths.SettingsFile, FileShare.None))
            new PopController(messages.Add).SaveStyle(PopStyle.Fan);

        Assert.StartsWith("The style wasn’t saved: ", Assert.Single(messages));
    });

    [Fact]
    public void Usage_is_translated()
    {
        Save("en");
        Assert.Equal(
            """
            Unknown command. Available commands:
            TaskbarPop.exe --install [--no-open]
            TaskbarPop.exe --group <group id>
            TaskbarPop.exe --settings [group id]
            TaskbarPop.exe --background
            TaskbarPop.exe --exit
            """.ReplaceLineEndings(), CommandLine.Usage.ReplaceLineEndings());
    }

    /* ---------- 點群組時已經有背景程式 ---------- */

    [Fact]
    public void Handing_a_click_to_the_resident_neither_reads_the_settings_nor_uses_any_text()
    {
        Save("en");
        var names = InstanceNames.ForResident();
        using var mutex = new Mutex(true, names.Mutex, out var owned);
        Assert.True(owned);
        using var received = new BlockingCollection<PopRequest>();
        using var stop = new CancellationTokenSource();
        _ = Task.Run(() => RequestPipe.ListenAsync(names.Pipe, received.Add, stop.Token));
        var reads = 0;
        // 設定檔被鎖住，任何人去讀都會丟出帶有檔名的例外。第一次取用文字時也會讀它。
        void Count(object? sender, FirstChanceExceptionEventArgs e)
        {
            if (e.Exception is IOException && e.Exception.Message.Contains(AppPaths.SettingsFile))
                Interlocked.Increment(ref reads);
        }

        using (new HeldFile(AppPaths.SettingsFile, FileShare.None))
        {
            AppDomain.CurrentDomain.FirstChanceException += Count;
            try
            {
                var exitCode = -1;
                // 擁有 Mutex 的是這個執行緒，要從別的執行緒送出才像另一個程序。
                Sta.Run(() => exitCode = Program.Main(["--group", "dev"]));
                Assert.Equal(0, exitCode);
                Assert.True(received.TryTake(out var request, TimeSpan.FromSeconds(5)));
                Assert.Equal((RequestKind.Group, "dev"), (request.Kind, request.GroupId));
                Assert.Equal(0, reads);

                // 確認上面的數法真的數得到。
                _ = Texts.Current;
                Assert.NotEqual(0, reads);
            }
            finally
            {
                AppDomain.CurrentDomain.FirstChanceException -= Count;
            }
        }
        stop.Cancel();
        mutex.ReleaseMutex();
    }

    /* ---------- 設定捷徑 ---------- */

    private const string ChineseName = "TaskbarPop 設定.lnk";
    private const string EnglishName = "TaskbarPop Settings.lnk";
    private const string OldExe = @"C:\old\TaskbarPop.exe";
    private const string Exe = @"C:\new\TaskbarPop.exe";

    private static string Shortcut(string name) => Path.Combine(AppPaths.ShortcutsFolder, name);

    private static IEnumerable<string?> ShortcutNames() =>
        Directory.GetFiles(AppPaths.ShortcutsFolder).Select(Path.GetFileName).Order(StringComparer.Ordinal);

    private static PopGroup Group(string id, string name) =>
        new(id, name, [new PopItem("記事本", null, Path.Combine(Environment.SystemDirectory, "notepad.exe"))]);

    private static IReadOnlyDictionary<string, string> Rebuild(PopGroup[] groups, PopGroup[]? empty = null, bool removeOld = true) =>
        ShortcutWriter.Rebuild(groups, empty ?? [], Exe, AppPaths.ShortcutsFolder, AppPaths.IconsFolder, removeOld);

    [Theory]
    [InlineData("zh-Hant", ChineseName, "en", EnglishName)]
    [InlineData("en", EnglishName, "zh-Hant", ChineseName)]
    public void Settings_shortcut_is_renamed_with_the_language(string before, string oldName, string after, string newName) => Sta.Run(() =>
    {
        Save(before);
        Assert.Equal(Shortcut(oldName), ShortcutWriter.WriteSettings(AppPaths.ShortcutsFolder, OldExe));
        // 語言沒變就不重寫。
        Assert.False(ShortcutWriter.RenameSettings(AppPaths.ShortcutsFolder, Exe));
        Assert.Equal(OldExe, ShortcutWriter.Read(Shortcut(oldName)).Target);

        Save(after);
        Texts.Reload();
        Assert.True(ShortcutWriter.RenameSettings(AppPaths.ShortcutsFolder, Exe));

        Assert.Equal([newName], ShortcutNames());
        Assert.Equal(new ShortcutInfo(Exe, "--settings", @"C:\new", "", 0, "TaskbarPop.Settings"), ShortcutWriter.Read(Shortcut(newName)));
        Assert.False(ShortcutWriter.RenameSettings(AppPaths.ShortcutsFolder, Exe));
    });

    [Fact]
    public void Going_through_every_language_leaves_one_settings_shortcut_each_time() => Sta.Run(() =>
    {
        Save("de");
        ShortcutWriter.WriteSettings(AppPaths.ShortcutsFolder, Exe);
        var names = new List<string?>();
        foreach (var (choice, _) in Languages.All)
        {
            Save(Languages.ValueOf(choice));
            Texts.Reload();
            Assert.True(ShortcutWriter.RenameSettings(AppPaths.ShortcutsFolder, Exe));
            names.Add(Assert.Single(ShortcutNames()));
            Assert.Equal("--settings", ShortcutWriter.Read(Shortcut(names[^1]!)).Arguments);
        }

        Assert.Equal(
            [
                "TaskbarPop 設定.lnk", "TaskbarPop Settings.lnk", "TaskbarPop 设置.lnk", "TaskbarPop の設定.lnk", "TaskbarPop 설정.lnk",
                "Configuración de TaskbarPop.lnk", "Configurações do TaskbarPop.lnk", "Paramètres de TaskbarPop.lnk",
                "TaskbarPop-Einstellungen.lnk",
            ], names);
    });

    [Fact]
    public void Files_named_like_the_settings_shortcut_of_any_language_are_not_touched() => Sta.Run(() =>
    {
        Save("en");
        Directory.CreateDirectory(AppPaths.ShortcutsFolder);
        var others = Languages.All.Where(l => l.Choice != LanguageChoice.En).Select(l => l.Texts.SettingsTitle + ".lnk").ToList();
        foreach (var name in others)
            File.WriteAllText(Shortcut(name), $"mine {name}");

        ShortcutWriter.WriteSettings(AppPaths.ShortcutsFolder, Exe);
        Assert.False(ShortcutWriter.RenameSettings(AppPaths.ShortcutsFolder, Exe));

        Assert.Equal(others.Append(EnglishName).Order(StringComparer.Ordinal), ShortcutNames());
        Assert.All(others, name => Assert.Equal($"mine {name}", File.ReadAllText(Shortcut(name))));
    });

    [Fact]
    public void Only_one_settings_shortcut_is_left_when_both_names_exist() => Sta.Run(() =>
    {
        Save("en");
        var english = ShortcutWriter.WriteSettings(AppPaths.ShortcutsFolder, OldExe);
        File.Copy(english, Shortcut(ChineseName));

        Assert.True(ShortcutWriter.RenameSettings(AppPaths.ShortcutsFolder, Exe));

        Assert.Equal([EnglishName], ShortcutNames());
    });

    [Fact]
    public void Deleted_settings_shortcut_does_not_come_back_until_the_next_install() => Sta.Run(() =>
    {
        Save("en");
        Assert.False(ShortcutWriter.RenameSettings(AppPaths.ShortcutsFolder, Exe));
        Assert.False(Directory.Exists(AppPaths.ShortcutsFolder));

        Rebuild([Group("dev", "開發")]);
        Assert.False(ShortcutWriter.RenameSettings(AppPaths.ShortcutsFolder, Exe));
        Assert.Equal(["開發.lnk"], ShortcutNames());

        ShortcutWriter.WriteSettings(AppPaths.ShortcutsFolder, Exe);
        Assert.Equal([EnglishName, "開發.lnk"], ShortcutNames());
    });

    [Theory]
    [InlineData("taskbarpop settings")]
    [InlineData("TaskbarPop 設定")]
    [InlineData("TaskbarPop 设置")]
    [InlineData("TaskbarPop の設定")]
    [InlineData("TaskbarPop 설정")]
    [InlineData("configuración de taskbarpop")]
    [InlineData("Configurações do TaskbarPop")]
    [InlineData("Paramètres de TaskbarPop")]
    [InlineData("TaskbarPop-Einstellungen")]
    public void Group_never_takes_the_settings_name_of_any_language(string name) => Sta.Run(() =>
    {
        foreach (var language in new[] { "en", "zh-Hant", "de" })
        {
            Save(language);
            Texts.Reload();
            Assert.Equal(Shortcut($"{name} (g-1).lnk"), Rebuild([Group("g-1", name)])["g-1"]);
        }
    });

    [Fact]
    public void Group_with_apps_gives_the_name_back_to_the_settings_shortcut() => Sta.Run(() =>
    {
        Save("en");
        Directory.CreateDirectory(AppPaths.ShortcutsFolder);
        // 舊版沒有保留英文的名稱。
        ShortcutWriter.Write(Shortcut(EnglishName), "dev", OldExe, "");
        ShortcutWriter.Write(Shortcut("other.lnk"), "x", Path.Combine(Environment.SystemDirectory, "notepad.exe"), "");

        Rebuild([Group("dev", "TaskbarPop Settings")]);
        ShortcutWriter.WriteSettings(AppPaths.ShortcutsFolder, Exe);

        Assert.Equal(["TaskbarPop Settings (dev).lnk", EnglishName, "other.lnk"], ShortcutNames());
        Assert.Equal("--group dev", ShortcutWriter.Read(Shortcut("TaskbarPop Settings (dev).lnk")).Arguments);
        Assert.Equal("--settings", ShortcutWriter.Read(Shortcut(EnglishName)).Arguments);
    });

    [Theory]
    [InlineData("foreign")]
    [InlineData("empty group")]
    [InlineData("errors")]
    [InlineData("settings with a group")]
    public void Occupied_name_is_left_alone_and_the_old_settings_shortcut_stays(string occupant) => Sta.Run(() =>
    {
        Save("zh-Hant");
        ShortcutWriter.WriteSettings(AppPaths.ShortcutsFolder, OldExe);
        var target = occupant == "foreign" ? Path.Combine(Environment.SystemDirectory, "notepad.exe") : OldExe;
        ShortcutWriter.Write(Shortcut(EnglishName), "dev", target, "");
        if (occupant == "settings with a group")
            WriteSettingsForGroup(Shortcut(EnglishName));
        var before = (File.ReadAllBytes(Shortcut(EnglishName)), File.ReadAllBytes(Shortcut(ChineseName)));

        Save("en");
        Texts.Reload();
        Rebuild([], occupant == "empty group" ? [new PopGroup("dev", "TaskbarPop Settings", [])] : [], removeOld: occupant != "errors");
        var rename = Assert.Throws<IOException>(() => ShortcutWriter.RenameSettings(AppPaths.ShortcutsFolder, Exe));
        var write = Assert.Throws<IOException>(() => ShortcutWriter.WriteSettings(AppPaths.ShortcutsFolder, Exe));

        var expected = $"Another shortcut already exists at “{Shortcut(EnglishName)}”, so it wasn’t replaced.";
        Assert.Equal((expected, expected), (rename.Message, write.Message));
        Assert.Equal(before.Item1, File.ReadAllBytes(Shortcut(EnglishName)));
        Assert.Equal(before.Item2, File.ReadAllBytes(Shortcut(ChineseName)));
        Assert.Equal([EnglishName, ChineseName], ShortcutNames());
    });

    /// <summary>使用者自己做的捷徑：打開設定並選到某一組。</summary>
    private static void WriteSettingsForGroup(string path)
    {
        dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell")!)!;
        dynamic link = shell.CreateShortcut(path);
        link.Arguments = "--settings dev";
        link.Save();
    }

    [Fact]
    public void Other_languages_name_used_by_the_user_is_not_removed() => Sta.Run(() =>
    {
        Save("en");
        Directory.CreateDirectory(AppPaths.ShortcutsFolder);
        File.WriteAllText(Shortcut(ChineseName), "mine");

        ShortcutWriter.WriteSettings(AppPaths.ShortcutsFolder, Exe);

        Assert.Equal([EnglishName, ChineseName], ShortcutNames());
        Assert.Equal("mine", File.ReadAllText(Shortcut(ChineseName)));
    });

    /* ---------- 安裝 ---------- */

    private static (int ExitCode, string[] Messages) Install()
    {
        var messages = new List<string>();
        return (Installer.Run(openFolder: false, Exe, messages.Add), [.. messages]);
    }

    [Fact]
    public void Installing_points_the_settings_shortcut_at_the_current_program() => Sta.Run(() =>
    {
        Save("en");
        File.WriteAllText(AppPaths.GroupsFile, """{ "groups": [ { "id": "dev", "name": "開發", "items": [ { "path": "C:\\x" } ] } ] }""");
        ShortcutWriter.WriteSettings(AppPaths.ShortcutsFolder, OldExe);
        File.Move(Shortcut(EnglishName), Shortcut(ChineseName));

        var (exitCode, messages) = Install();

        Assert.Equal(0, exitCode);
        Assert.Empty(messages);

        Assert.Equal([EnglishName, "開發.lnk"], ShortcutNames());
        Assert.Equal(Exe, ShortcutWriter.Read(Shortcut(EnglishName)).Target);
    });

    [Fact]
    public void Install_finishes_when_the_settings_shortcut_cannot_be_written() => Sta.Run(() =>
    {
        Save("en");
        File.WriteAllText(AppPaths.GroupsFile, """{ "groups": [ { "id": "dev", "name": "開發", "items": [ { "path": "C:\\x" } ] } ] }""");
        Directory.CreateDirectory(AppPaths.ShortcutsFolder);
        File.WriteAllText(Shortcut(EnglishName), "mine");

        var (exitCode, messages) = Install();

        Assert.Equal(0, exitCode);
        Assert.Equal(
            [$"The shortcuts weren’t updated: Another shortcut already exists at “{Shortcut(EnglishName)}”, so it wasn’t replaced."], messages);
        Assert.Equal([EnglishName, "開發.lnk"], ShortcutNames());
        Assert.Equal("mine", File.ReadAllText(Shortcut(EnglishName)));
        Assert.Contains("so it wasn’t replaced.", TestHome.ErrorLog);
    });

    [Fact]
    public void Install_still_reports_errors_in_the_groups_file() => Sta.Run(() =>
    {
        Save("en");
        File.WriteAllText(AppPaths.GroupsFile, "{}");
        var (exitCode, messages) = Install();
        Assert.Equal(1, exitCode);
        Assert.Equal(["groups.json has no “groups” list."], messages);

        File.WriteAllText(AppPaths.GroupsFile, """{ "groups": [] }""");
        (exitCode, messages) = Install();
        Assert.Equal(0, exitCode);
        Assert.Equal(["There are no groups yet. Open “TaskbarPop Settings” to add one."], messages);
    });

    [Fact]
    public void First_groups_are_named_in_the_current_language_and_never_renamed()
    {
        Save("en");
        PopItem[] installed =
        [
            .. new[]
            {
                "Google Chrome", "Microsoft Edge", "LINE", "Discord", "Notion", "Obsidian", "Spotify", "OBS Studio",
                "Steam", "Epic Games Launcher", "Visual Studio Code", "Claude", "Figma",
            }.Select(name => new PopItem(name, name, null)),
            new("終端機", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", null),
        ];
        Assert.True(DefaultGroups.WriteIfMissing(AppPaths.GroupsFile, () => installed));
        var written = File.ReadAllBytes(AppPaths.GroupsFile);
        var groups = GroupConfigLoader.Load(AppPaths.GroupsFile).Groups;
        Assert.Equal(
            [
                ("browser", "Browsers"), ("chat", "Chat"), ("work", "Work"), ("media", "Media"), ("games", "Games"),
                ("dev", "Development"), ("ai-design", "AI & Design"),
            ],
            groups.Select(g => (g.Id, g.Name)));
        Assert.Equal(new PopItem("終端機", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", null), groups[5].Items[1]);

        Save("zh-Hant");
        Texts.Reload();
        Assert.False(DefaultGroups.WriteIfMissing(AppPaths.GroupsFile, () => installed));
        Assert.Equal(written, File.ReadAllBytes(AppPaths.GroupsFile));
    }
}
