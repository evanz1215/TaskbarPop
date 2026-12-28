using System.Reflection;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using TaskbarPop.Core;
using TaskbarPop.Settings;
using TaskbarPop.Shell;
using TaskbarPop.UI;
using TaskbarPop.Update;

namespace TaskbarPop.Tests;

/// <summary>設定視窗開著時換語言：畫面、錯誤、捷徑都跟著換，正在做的事不受影響。</summary>
[Collection(TestLanguage.Collection)]
public sealed partial class SettingsLanguageTests : IDisposable
{
    // 群組與 App 的名稱都用英文，畫面上剩下的中文就是漏翻的。
    private const string TwoGroups = """
        {
          "groups": [
            { "id": "dev", "name": "Dev", "items": [ { "name": "A", "path": "D:\\x\\a.exe" }, { "name": "B", "path": "D:\\x\\b.exe" } ] },
            { "id": "empty", "name": "Nothing", "items": [] }
          ]
        }
        """;

    private static readonly UpdateManifest NewVersion = new("1.10.0", 2_000_000, new string('a', 64), "AAAA");

    private const string ChineseTitle = "TaskbarPop 設定";
    private const string EnglishTitle = "TaskbarPop Settings";

    private readonly TempFolder _temp = new();
    private readonly TestHome _home;
    private readonly TestLanguage _language = new();
    private readonly SettingsFiles _files;

    public SettingsLanguageTests()
    {
        _home = new TestHome(_temp);
        _files = new SettingsFiles(
            AppPaths.GroupsFile, AppPaths.SettingsFile, AppPaths.ShortcutsFolder, AppPaths.IconsFolder, _temp.File("TaskbarPop.exe"),
            _temp.File("start"), _temp.File(@"updates\state.json"));
        File.WriteAllText(_files.Exe, "");
        // 版本那一列也要有狀態與連結。
        new UpdateState { Status = UpdateStatus.Available, Manifest = NewVersion, LastChecked = DateTimeOffset.UtcNow }.Write(_files.UpdateState!);
        File.WriteAllText(_files.Groups, TwoGroups);
        Save("zh-Hant");
    }

    public void Dispose()
    {
        _language.Dispose();
        _home.Dispose();
        SettingsScreen.DeleteWhenFree(_temp);
    }

    [GeneratedRegex(@"[\u3000-\u9FFF\uF900-\uFAFF\uFF00-\uFFEF]")]
    private static partial Regex Chinese();

    private void Save(string language) => File.WriteAllText(_files.Settings, $$"""{ "language": "{{language}}" }""");

    /// <summary>在別處改了 settings.json，等視窗跟上。</summary>
    private void SaveElsewhere(SettingsScreen screen, string language)
    {
        Save(language);
        var title = AllLanguages.Single(l => Core.Languages.ValueOf(l.Choice) == language).Texts.SettingsTitle;
        Ui.Until(() => screen.Window.Title == title, $"換成 {language}");
    }

    private void Run(Action<SettingsScreen> test, PinState pin = PinState.NotPinned, bool show = true) => Ui.Run(() =>
    {
        using var screen = new SettingsScreen(_files, pin, show);
        test(screen);
    });

    /// <summary>照選單的順序，不含跟隨系統。</summary>
    private static IReadOnlyList<(LanguageChoice Choice, Texts Texts)> AllLanguages => Core.Languages.All;

    private static ComboBox Languages(GeneralPage page) => (ComboBox)page.FindName("LanguageBox");

    /// <summary>三個頁面的所有文字，兩個群組都選過。</summary>
    private static List<string>[] Pages(SettingsScreen screen)
    {
        var list = (ListBox)screen.Groups().FindName("GroupList");
        list.SelectedIndex = 1;
        var empty = SettingsScreen.Words(screen.Window);
        list.SelectedIndex = 0;
        var filled = SettingsScreen.Words(screen.Window);
        screen.Look();
        var look = SettingsScreen.Words(screen.Window);
        screen.General();
        return [empty, filled, look, SettingsScreen.Words(screen.Window)];
    }

    /* ---------- 文字 ---------- */

    [Fact]
    public void Choosing_a_language_translates_every_page_and_choosing_the_first_one_brings_the_words_back() => Run(screen =>
    {
        screen.TurnOnAutoStart();
        var autoStart = (System.Windows.Controls.Primitives.ToggleButton)screen.General().FindName("AutoStartSwitch");
        Ui.Until(() => autoStart.IsChecked == true, "開機自動啟動的狀態");
        var before = Pages(screen);
        Assert.Equal(ChineseTitle, screen.Window.Title);
        Assert.Contains("還沒有 App", before[0]);
        Assert.Contains("移除「A」", before[1]);
        Assert.Contains("開啟", before[3]);
        Assert.Contains("自動更新", before[3]);
        Assert.Contains("有新版 1.10.0。", before[3]);

        Languages(screen.General()).SelectedIndex = 2;

        Assert.Equal("""{ "language": "en" }""" + "\n", File.ReadAllText(_files.Settings));
        Assert.Equal(EnglishTitle, screen.Window.Title);
        Assert.Equal(
            ["Groups", "Appearance", "General"],
            screen.Nav.Items.Cast<ListBoxItem>().Select(i => System.Windows.Automation.AutomationProperties.GetName(i)));
        var after = Pages(screen);
        Assert.DoesNotContain(after.SelectMany(words => words), w => w is not ("繁體中文" or "简体中文" or "日本語") && Chinese().IsMatch(w));
        // 沒有漏掉整塊文字，上面的檢查才算數。
        Assert.Equal(before.Select(words => words.Count), after.Select(words => words.Count));
        Assert.Contains("No apps yet", after[0]);
        Assert.Contains("Add at least one app first.", after[0]);
        Assert.Contains("2 apps", after[1]);
        Assert.Contains("Remove “A”", after[1]);
        Assert.Contains("Drag to reorder, or press the Up and Down keys", after[1]);
        Assert.Contains("Always dark", after[2]);
        Assert.Contains("On", after[3]);
        Assert.Contains("繁體中文", after[3]);
        foreach (var word in new[] { "Update automatically", $"Version {UpdateVersion.Current}", "Version 1.10.0 is available.", "Update now", "What’s new" })
            Assert.Contains(word, after[3]);

        Languages(screen.General()).SelectedIndex = 1;

        Assert.Equal(ChineseTitle, screen.Window.Title);
        Assert.Equal(before, Pages(screen));
        Assert.Null(screen.Notice);
    });

    /// <summary>這種語言的每一句，參數代入畫面上可能出現的名稱與數量。</summary>
    private static HashSet<string> SentencesOf(Texts texts)
    {
        object[] ArgumentsOf(ParameterInfo parameter) => parameter.ParameterType == typeof(int)
            ? [.. Enumerable.Range(0, GroupConfigLoader.MaxItems + 1).Cast<object>()]
            : ["Dev", "Nothing", "A", "B", UpdateVersion.Current, NewVersion.Version];
        return typeof(Texts).GetMethods(BindingFlags.Public | BindingFlags.Instance | BindingFlags.DeclaredOnly)
            .SelectMany(m => m.GetParameters()
                .Aggregate(new List<object[]> { Array.Empty<object>() }, (all, p) => [.. all.SelectMany(a => ArgumentsOf(p).Select(v => (object[])[.. a, v]))])
                .Select(arguments => (string)m.Invoke(texts, arguments)!))
            .ToHashSet();
    }

    [Fact]
    public void Every_language_in_the_menu_translates_the_title_the_navigation_and_every_page() => Run(screen =>
    {
        screen.TurnOnAutoStart();
        var autoStart = (System.Windows.Controls.Primitives.ToggleButton)screen.General().FindName("AutoStartSwitch");
        Ui.Until(() => autoStart.IsChecked == true, "開機自動啟動的狀態");
        var before = Pages(screen);
        // 使用者的資料、語言自己的名稱與檔名，每種語言都相同。
        string[] untranslated = ["Dev", "Nothing", "A", "B", .. AllLanguages.Select(l => l.Texts.OwnName)];

        for (var i = 0; i < AllLanguages.Count; i++)
        {
            var (choice, texts) = AllLanguages[i];
            Languages(screen.General()).SelectedIndex = i + 1;

            Assert.Equal($$"""{ "language": "{{Core.Languages.ValueOf(choice)}}" }""", File.ReadAllText(_files.Settings).TrimEnd());
            Assert.Equal(texts.SettingsTitle, screen.Window.Title);
            Assert.Equal(
                [texts.GroupsPage, texts.AppearancePage, texts.GeneralPage],
                screen.Nav.Items.Cast<ListBoxItem>().Select(item => System.Windows.Automation.AutomationProperties.GetName(item)));
            var pages = Pages(screen);
            var known = SentencesOf(texts);
            Assert.Equal([], pages.SelectMany(words => words).Distinct().Where(w => !known.Contains(w) && !untranslated.Contains(w)));
            Assert.Equal(before.Select(words => words.Count), pages.Select(words => words.Count));
        }

        Languages(screen.General()).SelectedIndex = 1;

        Assert.Equal(ChineseTitle, screen.Window.Title);
        Assert.Equal(before, Pages(screen));
        Assert.Null(screen.Notice);
    });

    [Fact]
    public void Time_of_the_last_check_is_written_as_in_the_chosen_language() => Run(screen =>
    {
        var checkedAt = new DateTimeOffset(new DateTime(2026, 12, 27, 15, 4, 5, DateTimeKind.Local));
        new UpdateState { Status = UpdateStatus.UpToDate, LastChecked = checkedAt }.Write(_files.UpdateState!);
        var page = screen.General();
        var status = (TextBlock)page.FindName("StatusText");

        var shown = AllLanguages.Select((_, i) =>
        {
            Languages(page).SelectedIndex = i + 1;
            return status.Text;
        }).ToList();

        Assert.Equal(
            [
                "已經是最新版。上次檢查：2026/12/27 下午3:04",
                "You’re up to date. Last checked: 12/27/2026 3:04 PM",
                "已是最新版本。上次检查：2026/12/27 15:04",
                "最新バージョンです。前回の確認：2026/12/27 15:04",
                "최신 버전입니다. 마지막 확인: 2026. 12. 27. 오후 3:04",
                "Tienes la última versión. Última comprobación: 27/12/2026 15:04",
                "Você tem a versão mais recente. Última verificação: 27/12/2026 15:04",
                "Vous avez la dernière version. Dernière vérification\u00A0: 27/12/2026 15:04",
                "Sie haben die neueste Version. Zuletzt geprüft: 27.12.2026 15:04",
            ], shown);
    });

    [Fact]
    public void Language_menu_shows_the_saved_choice_and_names_languages_in_their_own_words() => Run(screen =>
    {
        var choices = Languages(screen.General());
        string[] names = ["繁體中文", "English", "简体中文", "日本語", "한국어", "Español", "Português (Brasil)", "Français", "Deutsch"];
        Assert.Equal(["跟隨系統", .. names], choices.Items.Cast<object>().Select(i => i.ToString()));
        Assert.Equal((1, "繁體中文"), (choices.SelectedIndex, choices.Text));

        SaveElsewhere(screen, "en");
        Assert.Equal(["Use system setting", .. names], choices.Items.Cast<object>().Select(i => i.ToString()));
        Assert.Equal((2, "English"), (choices.SelectedIndex, choices.Text));

        // 測試的系統語言是中文，選的時候選單上還是英文。
        choices.SelectedIndex = 0;

        Assert.Equal("""{ "language": "system" }""" + "\n", File.ReadAllText(_files.Settings));
        Assert.Equal(ChineseTitle, screen.Window.Title);
        Assert.Equal((0, "跟隨系統"), (choices.SelectedIndex, choices.Text));
        Ui.Settle();
        Assert.Contains("跟隨系統", SettingsScreen.All<TextBlock>(choices).Select(t => t.Text));
    });

    [Fact]
    public void Notice_button_is_translated_while_the_notice_is_open() => Run(screen =>
    {
        var remove = (Button)SettingsScreen.All<Button>(screen.Groups()).Single(b => b.ToolTip as string == "刪除群組");
        SettingsScreen.Click(remove);
        Assert.Equal(("已刪除「Dev」。", "復原"), (screen.Notice, screen.NoticeButton.Content));

        Languages(screen.General()).SelectedIndex = 2;
        Assert.Equal(("已刪除「Dev」。", "Undo"), (screen.Notice, screen.NoticeButton.Content));
        SettingsScreen.Click(screen.NoticeButton);
        Assert.Equal(2, ((ListBox)screen.Groups().FindName("GroupList")).Items.Count);

        SaveElsewhere(screen, "zh-Hant");
        ((NameBox)screen.Groups().FindName("GroupName")).Text = new string('x', 41);
        Assert.Equal(("名稱最多 40 個字。", "知道了"), (screen.Notice, screen.NoticeButton.Content));
        SaveElsewhere(screen, "en");
        Assert.Equal("OK", screen.NoticeButton.Content);
    });

    [Fact]
    public void Selection_page_and_typing_survive_and_the_typed_name_is_saved() => Run(screen =>
    {
        var page = screen.Groups();
        var list = (ListBox)page.FindName("GroupList");
        list.SelectedIndex = 1;
        var name = (NameBox)page.FindName("GroupName");
        var focused = FocusManager.GetFocusedElement(screen.Window);
        // 結尾的空白不會存，重填名稱時就會不見。
        name.Text = "Work ";
        name.CaretIndex = 2;

        SaveElsewhere(screen, "en");

        Assert.Equal((0, 1), (screen.Nav.SelectedIndex, list.SelectedIndex));
        Assert.Equal(("Work ", 2), (name.Text, name.CaretIndex));
        Assert.Same(focused, FocusManager.GetFocusedElement(screen.Window));
        // 換語言時就存了，不用等 400ms。
        Assert.Equal(["Work"], GroupConfigLoader.Load(_files.Groups).EmptyGroups.Select(g => g.Name));
        Assert.Null(screen.Notice);
    });

    [Fact]
    public void Preview_is_neither_redrawn_nor_replayed() => Run(screen =>
    {
        var stage = screen.Look().Stage;
        Ui.Until(() => stage is { View: not null, IsPlaying: false }, "預覽播完");
        var view = stage.View;

        SaveElsewhere(screen, "en");
        Ui.Wait(300);

        Assert.Same(view, stage.View);
        Assert.False(stage.IsPlaying);
    });

    [Fact]
    public void Preview_ignores_what_a_click_on_an_open_app_does() => Run(screen =>
    {
        // 先建立一般頁，它的開關變了就表示視窗已經收到檔案的變動。
        var openWindows = (System.Windows.Controls.Primitives.ToggleButton)screen.General().FindName("OpenWindowsSwitch");
        var stage = screen.Look().Stage;
        Ui.Until(() => stage is { View: not null, IsPlaying: false }, "預覽播完");
        var view = stage.View;

        File.WriteAllText(_files.Settings, """{ "language": "zh-Hant", "whenRunning": "launch" }""");
        Ui.Until(() => openWindows.IsChecked == false, "視窗跟上");

        Assert.Same(view, stage.View);
        Assert.False(stage.IsPlaying);
        Ui.Wait(300);
        Assert.Same(view, stage.View);
        Assert.False(stage.IsPlaying);
    });

    /* ---------- 設定檔讀不到或存不進去 ---------- */

    [Fact]
    public void English_stays_while_the_settings_cannot_be_read()
    {
        Save("en");
        Run(screen =>
        {
            Assert.Equal(EnglishTitle, screen.Window.Title);
            using (new HeldFile(_files.Settings, FileShare.None))
            {
                // 換到外觀頁會重讀設定。
                screen.Look();
                Assert.Equal(EnglishTitle, screen.Window.Title);
                Ui.Wait(1300);
                Assert.Equal((EnglishTitle, 2), (screen.Window.Title, Languages(screen.General()).SelectedIndex));
            }
            SaveElsewhere(screen, "zh-Hant");
        });
    }

    [Theory]
    [InlineData(FileShare.None)]
    [InlineData(FileShare.Read)]
    public void Language_that_cannot_be_saved_goes_back(FileShare share) => Run(screen =>
    {
        var choices = Languages(screen.General());
        using (new HeldFile(_files.Settings, share))
            choices.SelectedIndex = 2;

        Assert.Equal((1, "繁體中文"), (choices.SelectedIndex, choices.Text));
        Assert.Equal(ChineseTitle, screen.Window.Title);
        Assert.Equal("沒有存下來：檔案正在被其他程式使用，或沒有寫入權限。", screen.Notice);
        Assert.Equal("""{ "language": "zh-Hant" }""", File.ReadAllText(_files.Settings));
    });

    [Fact]
    public void Window_catches_up_when_a_message_already_switched_the_language() => Run(screen =>
    {
        Save("en");
        // 顯示錯誤訊息之前會先重讀設定，這時視窗還沒收到檔案變動的通知。
        Assert.Equal("English", Texts.Reload().OwnName);
        Assert.Equal(ChineseTitle, screen.Window.Title);

        Ui.Until(() => screen.Window.Title == EnglishTitle, "視窗跟上");
    });

    [Fact]
    public void Closed_window_no_longer_changes_the_language() => Run(screen =>
    {
        Save("en");
        // 已經收到變動、還沒更新時就關閉。
        Ui.Wait(50);
        screen.Window.CloseForExit();
        Ui.Wait(600);

        Assert.Equal("繁體中文", Texts.Current.OwnName);
        Assert.Equal(ChineseTitle, screen.Window.Title);
    });

    /* ---------- groups.json 的錯誤 ---------- */

    [Fact]
    public void Errors_in_the_groups_file_are_shown_in_the_new_language()
    {
        File.WriteAllText(_files.Groups, "{}");
        Run(screen =>
        {
            var problems = (StackPanel)screen.Groups().FindName("ProblemList");
            string[] Shown() => [.. problems.Children.Cast<TextBlock>().Select(t => t.Text)];
            Assert.Equal(["groups.json 裡沒有 groups 清單。"], Shown());

            SaveElsewhere(screen, "en");
            Assert.Equal(["groups.json has no “groups” list."], Shown());
            Assert.DoesNotContain(SettingsScreen.Words(screen.Groups()), w => Chinese().IsMatch(w));

            File.WriteAllText(_files.Groups, TwoGroups);
            Ui.Until(() => ((Grid)screen.Groups().FindName("Editor")).Visibility == Visibility.Visible, "修好後恢復");
        });
    }

    /* ---------- 加入 App 的面板 ---------- */

    // 不顯示視窗，搜尋框才不會拿到焦點。
    [Fact]
    public void Open_picker_is_translated_and_keeps_what_was_checked() => Run(screen =>
    {
        SettingsScreen.Click((Button)screen.Groups().FindName("AddApp"));
        var picker = (AppPicker)screen.Find<ContentControl>("Overlay").Content;
        var shown = (ItemsControl)picker.FindName("AppList");
        Ui.Until(() => shown.ItemsSource is not null, "已安裝的 App 讀好", seconds: 60);
        var group = new PopGroup("dev", "Dev", [new PopItem("A", "id.A", null)]);
        picker.Show(new PickList([.. new[] { "A", "C", "D" }.Select(n => new PopItem(n, $"id.{n}", null))], group, new AppIcons(new StaThread("測試"))));
        PickRow[] Rows() => [.. shown.ItemsSource.Cast<PickRow>()];
        Rows()[2].IsChecked = true;
        string[] Look() =>
        [
            ((TextBlock)picker.FindName("Heading")).Text, ((TextBlock)picker.FindName("SearchHint")).Text,
            ((TextBlock)picker.FindName("NothingFound")).Text, ((TextBlock)picker.FindName("Note")).Text,
            (string)((Button)picker.FindName("Add")).Content, Rows()[0].Status,
        ];
        Assert.Equal(
            ["加入 App 到「Dev」", "搜尋已安裝的 App", "找不到這個 App，可以改用「瀏覽檔案…」選擇執行檔。", "還可以加 10 個", "加入 1 個", "已加入"], Look());
        var rows = Rows();

        SaveElsewhere(screen, "en");

        Assert.Same(picker, screen.Find<ContentControl>("Overlay").Content);
        Assert.Equal(
            ["Add apps to “Dev”", "Search installed apps", "App not found. Use “Browse files…” to choose its program file.", "Room for 10 more", "Add 1", "Added"],
            Look());
        Assert.Equal(rows, Rows());
        Assert.Equal([true, false, true], Rows().Select(r => r.IsChecked));
    }, show: false);

    /* ---------- 歡迎畫面 ---------- */

    [Fact]
    public void Welcome_page_is_translated_and_keeps_what_was_ticked() => Ui.Run(() =>
    {
        File.Delete(_files.Groups);
        using var screen = new SettingsScreen(_files, startBackground: () => { }, installed: () =>
            [.. new[] { "Firefox", "Vivaldi", "LINE" }.Select(name => new PopItem(name, $"id.{name}", null))]);
        var page = screen.Welcome!;
        var next = (Button)page.FindName("NextButton");
        Ui.Until(() => next.IsEnabled, "列出 App");
        var categories = ((ItemsControl)page.FindName("CategoryList")).Items.Cast<WelcomeCategory>().ToList();
        categories[0].Apps[0].IsChecked = false;
        Assert.Contains("瀏覽器", SettingsScreen.Words(page));

        SaveElsewhere(screen, "en");

        var words = SettingsScreen.Words(page);
        Assert.DoesNotContain(words, w => Chinese().IsMatch(w));
        foreach (var word in new[] { "Step 1 of 3", "Choose apps for your groups", "Browsers", "Chat", "Next" })
            Assert.Contains(word, words);
        Assert.Equal([false, true, false], categories.SelectMany(c => c.Apps).Select(a => a.IsChecked));

        SettingsScreen.Click(next);
        var group = GroupConfigLoader.Load(_files.Groups).Groups.Single();
        Assert.Equal(("browser", "Browsers", "Vivaldi"), (group.Id, group.Name, group.Items.Single().Name));
        Assert.DoesNotContain(SettingsScreen.Words(page), w => Chinese().IsMatch(w));
        SettingsScreen.Click(next);
        Assert.DoesNotContain(SettingsScreen.Words(page), w => Chinese().IsMatch(w));
    });

    /* ---------- 設定捷徑 ---------- */

    private const string ChineseName = ChineseTitle + ".lnk";
    private const string EnglishName = EnglishTitle + ".lnk";
    private const string OldExe = @"C:\old\TaskbarPop.exe";

    private string Shortcut(string name) => Path.Combine(_files.Shortcuts, name);

    private string[] ShortcutNames() => Directory.Exists(_files.Shortcuts)
        ? [.. Directory.GetFiles(_files.Shortcuts).Select(p => Path.GetFileName(p)).Order(StringComparer.Ordinal)]
        : [];

    /// <summary>已經安裝好的捷徑，檔名是現在的語言。</summary>
    private void Install() => Sta.Run(() =>
    {
        Texts.Reload();
        ShortcutWriter.WriteSettings(_files.Shortcuts, OldExe);
    });

    [Fact]
    public void Settings_shortcut_follows_the_language_from_the_menu_and_from_the_file()
    {
        Install();
        Run(screen =>
        {
            Languages(screen.General()).SelectedIndex = 2;
            Ui.Until(() => ShortcutNames() is [EnglishName], "改成英文名稱");
            Assert.Equal(new ShortcutInfo(_files.Exe, "--settings", _temp.Path, "", 0, "TaskbarPop.Settings"), ShortcutWriter.Read(Shortcut(EnglishName)));

            SaveElsewhere(screen, "zh-Hant");
            Ui.Until(() => ShortcutNames() is [ChineseName], "改回中文名稱");
            Assert.Null(screen.Notice);
        });
        Assert.Equal("", TestHome.ErrorLog);
    }

    [Fact]
    public void Only_one_settings_shortcut_exists_after_each_language()
    {
        Install();
        Run(screen =>
        {
            foreach (var i in Enumerable.Range(0, AllLanguages.Count).Reverse())
            {
                Languages(screen.General()).SelectedIndex = i + 1;
                var name = AllLanguages[i].Texts.SettingsTitle + ".lnk";
                Ui.Until(() => ShortcutNames() is [var only] && only == name, $"改名成 {name}");
            }
            Assert.Equal([ChineseName], ShortcutNames());
            Assert.Null(screen.Notice);
        });
        Assert.Equal("", TestHome.ErrorLog);
    }

    [Fact]
    public void Opening_the_window_renames_the_shortcut_but_never_brings_a_deleted_one_back()
    {
        Install();
        Save("en");
        Run(_ => Ui.Until(() => ShortcutNames() is [EnglishName], "打開時改名"));

        File.Delete(Shortcut(EnglishName));
        Run(screen =>
        {
            SaveElsewhere(screen, "zh-Hant");
            Ui.Wait(300);
        });
        Assert.Empty(ShortcutNames());
        Assert.Equal("", TestHome.ErrorLog);
    }

    [Fact]
    public void Group_that_had_the_name_gives_it_back()
    {
        File.WriteAllText(_files.Groups, TwoGroups.Replace("\"Dev\"", "\"TaskbarPop Settings\""));
        Install();
        // 舊版沒有保留英文的名稱。
        Sta.Run(() => ShortcutWriter.Write(Shortcut(EnglishName), "dev", OldExe, ""));
        Run(screen =>
        {
            SaveElsewhere(screen, "en");

            Ui.Until(() => ShortcutNames() is ["TaskbarPop Settings (dev).lnk", EnglishName], "群組讓出名稱");
            Assert.Equal("--group dev", ShortcutWriter.Read(Shortcut("TaskbarPop Settings (dev).lnk")).Arguments);
            Assert.Equal("--settings", ShortcutWriter.Read(Shortcut(EnglishName)).Arguments);
            Ui.Settle();
            Assert.Null(screen.Notice);
        });
    }

    [Theory]
    [InlineData("foreign")]
    [InlineData("empty group")]
    [InlineData("errors")]
    public void Occupied_name_is_reported_and_everything_stays(string occupant)
    {
        if (occupant == "errors")
            File.WriteAllText(_files.Groups, "{}");
        Install();
        Sta.Run(() => ShortcutWriter.Write(
            Shortcut(EnglishName), occupant == "empty group" ? "empty" : "dev",
            occupant == "foreign" ? Path.Combine(Environment.SystemDirectory, "notepad.exe") : OldExe, ""));
        var before = (File.ReadAllBytes(Shortcut(EnglishName)), File.ReadAllBytes(Shortcut(ChineseName)));
        var reason = $"Another shortcut already exists at “{Shortcut(EnglishName)}”, so it wasn’t replaced.";

        Run(screen =>
        {
            SaveElsewhere(screen, "en");
            Ui.Until(() => screen.Notice is not null, "提示");

            Assert.Equal($"The shortcuts weren’t updated: {reason}", screen.Notice);
            Assert.Equal((EnglishTitle, "English"), (screen.Window.Title, Texts.Current.OwnName));
        });
        Assert.Equal(before.Item1, File.ReadAllBytes(Shortcut(EnglishName)));
        Assert.Equal(before.Item2, File.ReadAllBytes(Shortcut(ChineseName)));
        Assert.Contains(reason, TestHome.ErrorLog);

        // 打開視窗時的那一次只寫進記錄檔。
        File.Delete(AppPaths.ErrorLogFile);
        Run(screen =>
        {
            Ui.Until(() => TestHome.ErrorLog.Contains(reason), "寫進記錄檔");
            Ui.Wait(200);
            Assert.Null(screen.Notice);
        });
        Assert.Equal(before.Item2, File.ReadAllBytes(Shortcut(ChineseName)));
    }

    [Theory]
    [InlineData("TaskbarPop Settings")]
    [InlineData("TaskbarPop 設定")]
    public void New_group_named_like_a_settings_shortcut_gets_its_id_in_the_file_name(string name) => Ui.Run(() =>
    {
        File.Delete(_files.Groups);
        var session = new GroupsSession(_files, _ => Task.FromResult(PinState.Unknown));
        session.Open();
        session.AddGroup();
        session.RenameGroup(name);
        session.AddFiles([@"D:\x\a.exe"]);

        Assert.True(session.SaveNow());
        Assert.True(session.WaitForShortcuts(TimeSpan.FromSeconds(60)));

        Assert.Equal([$"{name} ({session.SelectedId}).lnk"], ShortcutNames());
        session.Close();
    });

    [Fact]
    public void New_group_is_named_in_the_current_language_and_folder_problems_are_translated() => Ui.Run(() =>
    {
        Assert.StartsWith("打不開「捷徑資料夾」：", OpenTarget.ShortcutsFolder(_files));
        Save("en");
        Assert.StartsWith("Couldn’t open the shortcuts folder: ", OpenTarget.ShortcutsFolder(_files));

        var session = new GroupsSession(_files, _ => Task.FromResult(PinState.Unknown));
        session.Open();
        session.AddGroup();
        session.AddGroup();
        Assert.Equal(["Dev", "Nothing", "New group", "New group 2"], session.Groups.Select(g => g.Name));
        session.Close();
    });
}
