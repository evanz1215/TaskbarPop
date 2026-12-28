using System.Text.Json.Nodes;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using Microsoft.Win32;
using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.Settings;
using TaskbarPop.Shell;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

/// <summary>第一次打開的歡迎畫面：螢幕外的視窗、假的工作列、暫時的機碼與暫存資料夾。</summary>
// 會改 TASKBARPOP_HOME，也會寫 error.log。
[Collection(AppPaths.HomeVariable)]
public sealed class WelcomeTests : IDisposable
{
    private const string Command = "\"C:\\x\\TaskbarPop.exe\" --background";
    private const string NoAnswer = "Windows 還沒有回應。按「是」之後，這裡會自動更新。也可以再試一次。";

    private static readonly PopItem Chrome = new("Google Chrome", "Chrome", null);
    private static readonly PopItem Edge = new("Microsoft Edge", "MSEdge", null);
    private static readonly PopItem Line = new("LINE", "id.LINE", null);
    private static readonly PopItem Notion = new("Notion", "id.Notion", null);
    private static readonly PopItem Obsidian = new("Obsidian", "id.Obsidian", null);
    private static readonly PopItem[] Installed = [Obsidian, Notion, Line, Edge, Chrome, new("記事本", "id.Notepad", null)];

    private readonly TempFolder _temp = new();
    private readonly TestHome _home;
    private readonly SettingsFiles _files;
    private int _started;

    public WelcomeTests()
    {
        _home = new TestHome(_temp);
        _files = new SettingsFiles(
            _temp.File("groups.json"), _temp.File("settings.json"), _temp.File("shortcuts"), _temp.File("icons"), _temp.File("TaskbarPop.exe"),
            _temp.File("start"));
        File.WriteAllText(_files.Exe, "");
    }

    public void Dispose()
    {
        _home.Dispose();
        SettingsScreen.DeleteWhenFree(_temp);
    }

    /* ---------- 整個視窗 ---------- */

    private void Open(Action<SettingsScreen> test, PopItem[]? installed = null) => Ui.Run(() =>
    {
        using var screen = new SettingsScreen(_files, startBackground: () => _started++, installed: () => installed ?? Installed);
        if (screen.Welcome is { } page)
            Ui.Until(() => Next(page).IsEnabled, "列出 App");
        screen.Window.UpdateLayout();
        test(screen);
    });

    private static T Find<T>(WelcomePage page, string name) where T : class => (T)page.FindName(name);

    private static Button Next(WelcomePage page) => Find<Button>(page, "NextButton");

    private static WelcomeCategory[] Categories(WelcomePage page) => [.. Find<ItemsControl>(page, "CategoryList").Items.Cast<WelcomeCategory>()];

    private static string Problem(WelcomePage page) => Find<TextBlock>(page, "Problem").Text;

    /// <summary>輔助工具讀到的步驟、標題與按鈕。</summary>
    private static string[] Reads(WelcomePage page) =>
    [
        .. new UIElement[] { Find<TextBlock>(page, "StepText"), Find<TextBlock>(page, "Heading"), Next(page) }
            .Select(e => UIElementAutomationPeer.CreatePeerForElement(e).GetName()),
    ];

    private static readonly string[] FirstStep = ["第 1 步，共 3 步", "選擇要放進群組的 App", "下一步"];
    private static readonly string[] SecondStep = ["第 2 步，共 3 步", "把群組放到工作列", "下一步"];
    private static readonly string[] ThirdStep = ["第 3 步，共 3 步", "開機時自動啟動", "完成"];

    private string[] Shortcuts() => Directory.Exists(_files.Shortcuts)
        ? [.. Directory.GetFiles(_files.Shortcuts).Select(p => Path.GetFileName(p)).Order(StringComparer.Ordinal)]
        : [];

    private static void AssertOnGroupsPage(SettingsScreen screen)
    {
        Assert.Null(screen.Welcome);
        Assert.True(screen.Find<Grid>("Main").IsEnabled);
        Assert.Equal(0, screen.Nav.SelectedIndex);
        Assert.IsType<GroupsPage>(screen.Find<ContentControl>("PageHost").Content);
    }

    [Fact]
    public void Categories_with_two_apps_are_ticked_and_one_app_is_not() => Open(screen =>
    {
        Assert.Equal(FirstStep, Reads(screen.Welcome!));
        Assert.False(screen.Find<Grid>("Main").IsEnabled);

        Assert.Equal(
            ["瀏覽器 True：Google Chrome True、Microsoft Edge True", "通訊 False：LINE False", "工作 True：Notion True、Obsidian True"],
            Categories(screen.Welcome!).Select(c => $"{c.Name} {c.IsChecked}：{string.Join("、", c.Apps.Select(a => $"{a.Name} {a.IsChecked}"))}"));
        // 畫面上的勾選方塊，每個類別先是自己的，再來是它的 App。
        Assert.Equal(
            [
                ("瀏覽器", true), ("Google Chrome", true), ("Microsoft Edge", true), ("通訊", false), ("LINE", false),
                ("工作", true), ("Notion", true), ("Obsidian", true),
            ],
            SettingsScreen.All<CheckBox>(screen.Welcome!)
                .Select(box => (UIElementAutomationPeer.CreatePeerForElement(box).GetName(), box.IsChecked == true)));
    });

    [Fact]
    public void Ticking_a_category_and_its_apps_stay_together() => Open(screen =>
    {
        var boxes = SettingsScreen.All<CheckBox>(screen.Welcome!).Take(3).ToList();
        bool[] Ticked() => [.. boxes.Select(box => box.IsChecked == true)];

        boxes[1].IsChecked = false;
        Assert.Equal([true, false, true], Ticked());
        boxes[2].IsChecked = false;
        Assert.Equal([false, false, false], Ticked());
        boxes[2].IsChecked = true;
        Assert.Equal([true, false, true], Ticked());
        boxes[0].IsChecked = false;
        Assert.Equal([false, false, false], Ticked());
        boxes[0].IsChecked = true;
        Assert.Equal([true, true, true], Ticked());
    });

    [Fact]
    public void Next_writes_exactly_what_is_ticked_makes_the_shortcuts_and_starts_the_background_program_once() => Open(screen =>
    {
        var page = screen.Welcome!;
        var categories = Categories(page);
        categories[1].IsChecked = true;
        categories[2].Apps[0].IsChecked = false;
        Assert.Equal(0, _started);

        SettingsScreen.Click(Next(page));

        Assert.Equal(1, _started);
        Assert.Equal(SecondStep, Reads(page));
        var expected = JsonNode.Parse("""
            {
              "groups": [
                { "id": "browser", "name": "瀏覽器", "items": [ { "name": "Google Chrome", "appId": "Chrome" }, { "name": "Microsoft Edge", "appId": "MSEdge" } ] },
                { "id": "chat", "name": "通訊", "items": [ { "name": "LINE", "appId": "id.LINE" } ] },
                { "id": "work", "name": "工作", "items": [ { "name": "Obsidian", "appId": "id.Obsidian" } ] }
              ]
            }
            """);
        var written = File.ReadAllText(_files.Groups);
        Assert.Equal(expected!.ToJsonString(), JsonNode.Parse(written)!.ToJsonString());
        // 和 --install 寫出來的一樣：一行一個 App。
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
                },
                {
                  "id": "chat",
                  "name": "通訊",
                  "items": [
                    { "name": "LINE", "appId": "id.LINE" }
                  ]
                },
                {
                  "id": "work",
                  "name": "工作",
                  "items": [
                    { "name": "Obsidian", "appId": "id.Obsidian" }
                  ]
                }
              ]
            }

            """.ReplaceLineEndings("\n"),
            written);
        Ui.Until(() => Shortcuts().Length == 3, "捷徑");
        Assert.Equal(new[] { "瀏覽器.lnk", "通訊.lnk", "工作.lnk" }.Order(StringComparer.Ordinal), Shortcuts());

        SettingsScreen.Click(Next(page));
        SettingsScreen.Click(Next(page));
        AssertOnGroupsPage(screen);
        Assert.Equal(1, _started);
        Assert.Equal(written, File.ReadAllText(_files.Groups));
        Assert.Equal("browser", screen.Window.SelectedGroupId);
        Assert.Equal("", TestHome.ErrorLog);
    });

    [Fact]
    public void Closing_before_next_writes_nothing()
    {
        Open(screen => Categories(screen.Welcome!)[1].IsChecked = true);

        Assert.False(File.Exists(_files.Groups));
        Assert.Empty(Shortcuts());
        Assert.Equal(0, _started);
        // 下次再顯示。
        Open(screen => Assert.Equal(FirstStep, Reads(screen.Welcome!)));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Without_any_group_an_empty_file_is_written_and_the_groups_page_opens(bool foundApps) => Open(screen =>
    {
        var page = screen.Welcome!;
        foreach (var category in Categories(page))
            category.IsChecked = false;
        Assert.Equal([FirstStep[0], FirstStep[1], "自己建立群組"], Reads(page));
        var nothing = Find<TextBlock>(page, "NoCategories");
        Assert.Equal(foundApps ? Visibility.Collapsed : Visibility.Visible, nothing.Visibility);
        Assert.Equal("沒有找到常見的 App。可以自己建立群組，再加入 App。", nothing.Text);
        Assert.Equal(foundApps ? Visibility.Visible : Visibility.Collapsed, Find<TextBlock>(page, "Hint").Visibility);

        SettingsScreen.Click(Next(page));

        Assert.Equal("{\n  \"groups\": []\n}\n", File.ReadAllText(_files.Groups));
        Assert.Equal(1, _started);
        AssertOnGroupsPage(screen);
        Assert.Null(screen.Window.SelectedGroupId);
        Assert.Empty(Shortcuts());
    }, foundApps ? null : []);

    [Fact]
    public void The_hint_appears_together_with_the_categories() => Ui.Run(() =>
    {
        using var ready = new ManualResetEventSlim();
        using var screen = new SettingsScreen(_files, startBackground: () => _started++, installed: () =>
        {
            ready.Wait(TimeSpan.FromSeconds(60));
            return Installed;
        });
        var page = screen.Welcome!;
        var (hint, nothing) = (Find<TextBlock>(page, "Hint"), Find<TextBlock>(page, "NoCategories"));
        Assert.Equal((Visibility.Visible, "正在找這台電腦上的 App…"), (nothing.Visibility, nothing.Text));
        Assert.Equal(Visibility.Collapsed, hint.Visibility);

        ready.Set();
        Ui.Until(() => Next(page).IsEnabled, "列出 App");

        Assert.Equal(Visibility.Collapsed, nothing.Visibility);
        Assert.Equal((Visibility.Visible, "這些是在這台電腦上找到的 App。勾選的類別會變成群組，之後都可以改。"), (hint.Visibility, hint.Text));
    });

    [Fact]
    public void Ticking_something_again_brings_the_next_button_back() => Open(screen =>
    {
        var page = screen.Welcome!;
        foreach (var category in Categories(page))
            category.IsChecked = false;

        Categories(page)[1].Apps[0].IsChecked = true;

        Assert.Equal(FirstStep, Reads(page));
    });

    [Fact]
    public void A_file_made_elsewhere_is_used_and_not_changed() => Open(screen =>
    {
        const string Elsewhere = """{ "groups": [ { "id": "mine", "name": "我的", "items": [ { "name": "A", "path": "D:\\x\\a.exe" } ] } ] }""";
        File.WriteAllText(_files.Groups, Elsewhere);

        SettingsScreen.Click(Next(screen.Welcome!));

        Assert.Equal(Elsewhere, File.ReadAllText(_files.Groups));
        AssertOnGroupsPage(screen);
        Assert.Equal("mine", screen.Window.SelectedGroupId);
        Assert.Equal(1, _started);
        Assert.Equal("", TestHome.ErrorLog);
    });

    [Fact]
    public void A_file_that_cannot_be_written_keeps_the_first_step_and_can_be_tried_again() => Open(screen =>
    {
        var page = screen.Welcome!;
        var tempFile = SafeFile.TempFor(_files.Groups);
        File.WriteAllText(tempFile, "");
        using (new HeldFile(tempFile, FileShare.None))
            SettingsScreen.Click(Next(page));

        Assert.Equal(FirstStep, Reads(page));
        Assert.Equal("沒有存下來：檔案正在被其他程式使用，或沒有寫入權限。", Problem(page));
        Assert.Equal(0, _started);
        Assert.False(File.Exists(_files.Groups));
        Assert.Contains("System.IO.IOException", TestHome.ErrorLog);

        SettingsScreen.Click(Next(page));

        Assert.Equal(SecondStep, Reads(page));
        Assert.Equal("", Problem(page));
        Assert.Equal(1, _started);
    });

    [Fact]
    public void A_shortcut_problem_is_shown_inside_the_welcome_page() => Open(screen =>
    {
        File.WriteAllText(_files.Shortcuts, "這裡應該是資料夾");

        SettingsScreen.Click(Next(screen.Welcome!));

        Ui.Until(() => Problem(screen.Welcome!).StartsWith("捷徑沒有更新：", StringComparison.Ordinal), "捷徑的錯誤");
        Assert.Null(screen.Notice);
        Assert.Equal(SecondStep, Reads(screen.Welcome!));
    });

    [Fact]
    public void Opening_settings_again_keeps_the_step() => Open(screen =>
    {
        SettingsScreen.Click(Next(screen.Welcome!));

        screen.Window.ShowGroup("work");
        Assert.Equal(SecondStep, Reads(screen.Welcome!));
        Assert.Equal("browser", screen.Window.SelectedGroupId);

        SettingsScreen.Click(Next(screen.Welcome!));
        SettingsScreen.Click(Next(screen.Welcome!));
        screen.Window.ShowGroup("work");
        Assert.Equal("work", screen.Window.SelectedGroupId);
    });

    [Fact]
    public void Other_ways_of_opening_have_no_welcome_page() => Ui.Run(() =>
    {
        using (var screen = new SettingsScreen(_files, installed: () => throw new InvalidOperationException("不用列出 App")))
            AssertOnGroupsPage(screen);
        File.WriteAllText(_files.Groups, """{ "groups": [] }""");

        using (var screen = new SettingsScreen(_files, startBackground: () => _started++))
            AssertOnGroupsPage(screen);

        Assert.Equal(1, _started);
    });

    [Fact]
    public void Apps_that_cannot_be_listed_leave_the_way_to_own_groups() => Ui.Run(() =>
    {
        using var screen = new SettingsScreen(_files, startBackground: () => _started++, installed: () => throw new InvalidOperationException("壞了"));
        Ui.Until(() => Next(screen.Welcome!).IsEnabled, "列出 App");

        Assert.Equal("自己建立群組", Next(screen.Welcome!).Content);
        Assert.Contains("壞了", TestHome.ErrorLog);
    });

    /* ---------- 焦點與鍵盤 ---------- */

    /// <summary>App 清單先不回來，呼叫 list 才列出並等到畫面更新。視窗只是以為自己在前景。</summary>
    private void OpenBeforeListing(Action<SettingsScreen, Action> test, PopItem[]? installed = null) => Ui.Run(() =>
    {
        using var ready = new ManualResetEventSlim();
        using var screen = new SettingsScreen(_files, startBackground: () => _started++, installed: () =>
        {
            ready.Wait(TimeSpan.FromSeconds(60));
            return installed ?? Installed;
        }) { IsForeground = true };
        test(screen, () =>
        {
            ready.Set();
            Ui.Until(() => Next(screen.Welcome!).IsEnabled, "列出 App");
        });
    });

    /// <summary>焦點所在的控制項，用名稱表示；第 1 步的勾選方塊是它的文字。</summary>
    private static string FocusIn(SettingsScreen screen) => FocusManager.GetFocusedElement(screen.Window) switch
    {
        CheckBox box => UIElementAutomationPeer.CreatePeerForElement(box).GetName(),
        FrameworkElement element => element.Name,
        _ => "",
    };

    private static void FocusOn(SettingsScreen screen, UIElement element) => FocusManager.SetFocusedElement(screen.Window, element);

    /// <summary>從 WPF 的輸入開始處理，不送出真的按鍵。沒有放開又按下同一個鍵，WPF 就當成自動重複。</summary>
    private static void Send(SettingsScreen screen, Key key, bool down = true)
    {
        // 測試的視窗沒有真的焦點，所以自己指定對象，也要自己接著送 Preview 之後的事件。
        var target = (UIElement)FocusManager.GetFocusedElement(screen.Window);
        var press = new KeyEventArgs(Keyboard.PrimaryDevice, PresentationSource.FromVisual(screen.Window)!, 0, key)
        {
            RoutedEvent = down ? Keyboard.PreviewKeyDownEvent : Keyboard.PreviewKeyUpEvent,
            Source = target,
        };
        InputManager.Current.ProcessInput(press);
        if (press.Handled)
            return;
        press.RoutedEvent = down ? Keyboard.KeyDownEvent : Keyboard.KeyUpEvent;
        target.RaiseEvent(press);
    }

    /// <summary>視窗回到前景時，WPF 把焦點還給原本的控制項；沒有的話是視窗自己。</summary>
    private static void GiveFocusTo(UIElement element) =>
        element.RaiseEvent(new KeyboardFocusChangedEventArgs(Keyboard.PrimaryDevice, 0, null, null) { RoutedEvent = Keyboard.GotKeyboardFocusEvent });

    [Fact]
    public void Each_step_starts_on_the_first_category_or_the_main_button() => OpenBeforeListing((screen, list) =>
    {
        var page = screen.Welcome!;
        page.TakeFocus();
        Assert.Equal("Heading", FocusIn(screen));

        list();
        Assert.Equal("瀏覽器", FocusIn(screen));

        SettingsScreen.Click(Next(page));
        Assert.Equal(SecondStep, Reads(page));
        Assert.Equal("NextButton", FocusIn(screen));

        Ui.Until(() => Find<ItemsControl>(page, "GroupList").Items.Cast<WelcomeGroup>().All(g => g.CanPut), "查釘選狀態");
        screen.Window.UpdateLayout();
        FocusOn(screen, Put(page, "瀏覽器"));
        Assert.Equal("Put", FocusIn(screen));
        SettingsScreen.Click(Next(page));
        Assert.Equal(ThirdStep, Reads(page));
        Assert.Equal("NextButton", FocusIn(screen));
    });

    [Fact]
    public void Without_categories_the_first_step_starts_on_the_main_button() => OpenBeforeListing((screen, list) =>
    {
        screen.Welcome!.TakeFocus();
        Assert.Equal("Heading", FocusIn(screen));

        list();

        Assert.Equal("NextButton", FocusIn(screen));
    }, []);

    [Fact]
    public void Coming_to_the_front_again_leaves_the_focus_in_use() => Open(screen =>
    {
        screen.Welcome!.TakeFocus();
        Assert.Equal("瀏覽器", FocusIn(screen));
        FocusOn(screen, SettingsScreen.All<CheckBox>(screen.Welcome!).ElementAt(3));

        screen.Welcome!.TakeFocus();

        Assert.Equal("通訊", FocusIn(screen));
    });

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void A_window_without_focus_does_not_take_it_and_starts_in_place_later(bool hadFocus) => OpenBeforeListing((screen, list) =>
    {
        if (hadFocus)
            screen.Welcome!.TakeFocus();
        screen.IsForeground = false;

        list();
        Ui.Settle();
        Assert.Equal(hadFocus ? "Heading" : "", FocusIn(screen));

        GiveFocusTo(hadFocus ? Find<TextBlock>(screen.Welcome!, "Heading") : screen.Window);
        Assert.Equal("瀏覽器", FocusIn(screen));

        // 只放一次，之後使用者移走就不動。
        FocusOn(screen, Next(screen.Welcome!));
        GiveFocusTo(Next(screen.Welcome!));
        Assert.Equal("NextButton", FocusIn(screen));
    });

    [Fact]
    public void Holding_enter_goes_only_one_step() => Open(screen =>
    {
        var page = screen.Welcome!;
        screen.IsForeground = true;
        FocusOn(screen, Next(page));

        for (var i = 0; i < 5; i++)
            Send(screen, Key.Enter);
        Assert.Equal(SecondStep, Reads(page));
        Assert.Equal(1, _started);

        Send(screen, Key.Enter, down: false);
        Assert.Equal(SecondStep, Reads(page));
        Send(screen, Key.Enter);
        Assert.Equal(ThirdStep, Reads(page));
    });

    [Fact]
    public void Space_held_since_before_the_button_had_focus_does_not_press_it() => OpenBeforeListing((screen, list) =>
    {
        var page = screen.Welcome!;
        page.TakeFocus();
        Send(screen, Key.Space);
        list();
        Assert.Equal("NextButton", FocusIn(screen));

        Send(screen, Key.Space);
        Send(screen, Key.Space, down: false);

        Assert.Same(page, screen.Welcome);
        Assert.Equal(0, _started);
        Assert.False(File.Exists(_files.Groups));
    }, []);

    [Fact]
    public void The_step_and_the_title_are_announced() => Open(screen =>
        Assert.Equal(
            [AutomationLiveSetting.Polite, AutomationLiveSetting.Polite],
            new[] { "StepText", "Heading" }.Select(name =>
                UIElementAutomationPeer.CreatePeerForElement(Find<TextBlock>(screen.Welcome!, name)).GetLiveSetting())));

    /* ---------- 第 3 步 ---------- */

    /// <summary>沒有設定 TASKBARPOP_HOME 時才能改開機自動啟動；檔案仍然都在暫存資料夾。</summary>
    private static void WithoutHome(Action test)
    {
        var before = Environment.GetEnvironmentVariable(AppPaths.HomeVariable);
        Environment.SetEnvironmentVariable(AppPaths.HomeVariable, null);
        try { test(); }
        finally { Environment.SetEnvironmentVariable(AppPaths.HomeVariable, before); }
    }

    [Theory]
    [InlineData(true, Command)]
    [InlineData(false, null)]
    public void Auto_start_is_on_by_default_and_written_only_when_finished(bool on, string? command) => WithoutHome(() => Open(screen =>
    {
        var page = screen.Welcome!;
        SettingsScreen.Click(Next(page));
        SettingsScreen.Click(Next(page));
        Assert.Equal(ThirdStep, Reads(page));
        var autoStart = Find<ToggleButton>(page, "AutoStartSwitch");
        Assert.Equal((true, true), (autoStart.IsEnabled, autoStart.IsChecked));

        autoStart.IsChecked = on;
        Assert.Null(screen.AutoStartCommand);
        SettingsScreen.Click(Next(page));

        Assert.Equal(command, screen.AutoStartCommand);
        AssertOnGroupsPage(screen);
        Assert.Equal(on, ((ToggleButton)screen.General().FindName("AutoStartSwitch")).IsChecked);
    }));

    [Theory]
    [InlineData(1)]
    [InlineData(2)]
    public void Closing_later_keeps_the_groups_and_leaves_auto_start_off(int next) => WithoutHome(() =>
    {
        Open(screen =>
        {
            for (var i = 0; i < next; i++)
                SettingsScreen.Click(Next(screen.Welcome!));
            screen.Window.CloseForExit();
            Assert.Null(screen.AutoStartCommand);
        });

        Assert.Equal(["browser", "work"], GroupConfigLoader.Load(_files.Groups).Groups.Select(g => g.Id));
        Open(screen =>
        {
            AssertOnGroupsPage(screen);
            Assert.Null(screen.AutoStartCommand);
        });
    });

    [Fact]
    public void Auto_start_cannot_be_changed_with_a_custom_home() => Open(screen =>
    {
        var page = screen.Welcome!;
        SettingsScreen.Click(Next(page));
        SettingsScreen.Click(Next(page));
        var autoStart = Find<ToggleButton>(page, "AutoStartSwitch");
        Assert.Equal((false, false), (autoStart.IsEnabled, autoStart.IsChecked));

        SettingsScreen.Click(Next(page));

        Assert.Null(screen.AutoStartCommand);
        AssertOnGroupsPage(screen);
        Assert.Null(screen.Notice);
    });

    /* ---------- 第 2 步 ---------- */

    private readonly FakePin _taskbar = new();
    private readonly FakeClock _clock = new();
    private readonly Dictionary<string, Func<Task<PinState>>> _find = [];

    /// <summary>只有歡迎畫面，沒有視窗；三個群組都勾選，已經到第 2 步。</summary>
    private void OnTaskbarStep(Action<WelcomePage, GroupsSession> test, bool startMenu = true) => Ui.Run(() =>
    {
        var files = startMenu ? _files : _files with { StartMenu = null };
        var session = new GroupsSession(
            files, id => _find.TryGetValue(id, out var find) ? find() : Task.FromResult(PinState.NotPinned), _taskbar, () => true, _clock);
        session.Open();
        // 位置是空的機碼，這些測試不會寫到。
        var page = new WelcomePage(
            session, files, new AutoStart(@"Software\TaskbarPop-test-none", @"Software\TaskbarPop-test-none", "x"),
            new AppIcons(new StaThread("測試")), new LiveTexts(), () => _started++, () => false);
        session.Noticed += notice => page.ShowProblem(notice.Text, notice.OffersFolder);
        page.Show(Installed);
        Categories(page)[1].IsChecked = true;
        SettingsScreen.Click(Next(page));
        Layout(page);
        try { test(page, session); }
        finally
        {
            Assert.True(session.WaitForShortcuts(TimeSpan.FromSeconds(60)), "捷徑沒有做完");
            Ui.Settle();
            session.Close();
        }
    });

    private static void Layout(WelcomePage page)
    {
        page.Measure(new Size(700, 480));
        page.Arrange(new Rect(0, 0, 700, 480));
        page.UpdateLayout();
        Ui.Settle();
    }

    /// <summary>畫面上每一組的名稱、狀態與按鈕：可以按、不能按或沒有。</summary>
    private static string[] Rows(WelcomePage page)
    {
        Layout(page);
        var list = Find<ItemsControl>(page, "GroupList");
        return
        [
            .. list.Items.Cast<WelcomeGroup>().Select(group =>
            {
                var button = Put(page, group.Name);
                var status = SettingsScreen.All<TextBlock>(list).Single(t => t.Name == "Status" && t.DataContext == group).Text;
                var state = button.Visibility != Visibility.Visible ? "沒有" : button.IsEnabled ? "可以按" : "不能按";
                return $"{group.Name}：{status}/{state}";
            }),
        ];
    }

    private static Button Put(WelcomePage page, string group) => SettingsScreen.All<Button>(Find<ItemsControl>(page, "GroupList"))
        .Single(b => b.Name == "Put" && ((WelcomeGroup)b.DataContext).Name == group);

    private void Ask(WelcomePage page, string group)
    {
        var before = _taskbar.Requested.Count;
        SettingsScreen.Click(Put(page, group));
        Ui.Until(() => _taskbar.Requested.Count > before, "發出請求");
    }

    private void Answer(WelcomePage page, bool pinned)
    {
        _taskbar.Answers[^1].SetResult(pinned);
        Ui.Until(() => Find<ItemsControl>(page, "GroupList").Items.Cast<WelcomeGroup>().All(g => g.Stage != PinStage.Waiting), "請求結束");
    }

    [Fact]
    public void Pinning_directly_does_not_mention_a_confirmation_and_failing_offers_the_folder()
    {
        _taskbar.IsDirect = true;
        OnTaskbarStep((page, _) =>
        {
            Assert.Equal(
                "想放的群組按「放到工作列」。現在不想放的話直接按「下一步」，之後可以在 TaskbarPop 的設定視窗裡放。", Find<TextBlock>(page, "Hint").Text);
            var folder = Find<Button>(page, "ProblemFolder");
            Assert.Equal(Visibility.Collapsed, folder.Visibility);

            Ask(page, "通訊");
            Answer(page, false);
            Assert.Equal("「通訊」沒有釘選。請按「打開資料夾」，在它的捷徑上按右鍵，選「釘選到工作列」。", Problem(page));
            Assert.Equal((Visibility.Visible, (object)"打開資料夾"), (folder.Visibility, folder.Content));

            Ask(page, "通訊");
            Assert.Equal(("", Visibility.Collapsed), (Problem(page), folder.Visibility));
            Answer(page, true);
            Assert.Equal(Visibility.Collapsed, folder.Visibility);
        });
    }

    [Fact]
    public void Each_group_remembers_its_own_state_and_only_one_request_is_sent() => OnTaskbarStep((page, _) =>
    {
        Assert.Equal(SecondStep, Reads(page));
        Assert.Equal(
            "Windows 跳出確認時，請按「是」。現在不想放的話直接按「下一步」，之後可以在 TaskbarPop 的設定視窗裡放。", Find<TextBlock>(page, "Hint").Text);
        Assert.Equal(["瀏覽器：/可以按", "通訊：/可以按", "工作：/可以按"], Rows(page));
        Assert.Equal(("放到工作列", "通訊"), (Put(page, "通訊").Content, UIElementAutomationPeer.CreatePeerForElement(Put(page, "通訊")).GetHelpText()));

        Ask(page, "通訊");
        // 等待時再按同一組或別組都沒有用。
        SettingsScreen.Click(Put(page, "通訊"));
        SettingsScreen.Click(Put(page, "工作"));
        Ui.Settle();
        Assert.Equal(["瀏覽器：/不能按", "通訊：等 Windows 確認…/不能按", "工作：/不能按"], Rows(page));
        Assert.Equal(["TaskbarPop.Group.chat"], _taskbar.Requested);

        Answer(page, true);
        Assert.Equal(["瀏覽器：/可以按", "通訊：已放到工作列/沒有", "工作：/可以按"], Rows(page));
        Assert.Equal("", Problem(page));

        Ask(page, "工作");
        Answer(page, true);
        Assert.Equal(["瀏覽器：/可以按", "通訊：已放到工作列/沒有", "工作：已放到工作列/沒有"], Rows(page));
        Assert.Equal(["TaskbarPop.Group.chat", "TaskbarPop.Group.work"], _taskbar.Requested);
        Assert.Equal(["工作.lnk", "通訊.lnk"], Directory.GetFiles(_files.StartMenu!).Select(p => Path.GetFileName(p)).Order(StringComparer.Ordinal));
    });

    [Fact]
    public void A_refused_group_says_why_and_can_be_asked_again() => OnTaskbarStep((page, _) =>
    {
        Ask(page, "瀏覽器");
        Answer(page, false);

        Assert.Equal("瀏覽器：/可以按", Rows(page)[0]);
        Assert.Equal("「瀏覽器」沒有釘選。Windows 沒有跳出確認的話，請確定通知已開啟，或重新開機後再試。", Problem(page));

        Ask(page, "瀏覽器");
        Assert.Equal("", Problem(page));
        Answer(page, true);
        Assert.Equal("瀏覽器：已放到工作列/沒有", Rows(page)[0]);
    });

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void A_group_without_an_answer_can_be_asked_again_and_a_late_yes_counts(bool askAgain) => OnTaskbarStep((page, _) =>
    {
        Ask(page, "瀏覽器");
        _clock.Advance(TimeSpan.FromSeconds(59.9));
        Assert.Equal("瀏覽器：等 Windows 確認…/不能按", Rows(page)[0]);
        _clock.Advance(TimeSpan.FromSeconds(0.2));
        Ui.Until(() => Problem(page) == NoAnswer, "不再等");
        Assert.Equal(["瀏覽器：/可以按", "通訊：/可以按", "工作：/可以按"], Rows(page));

        if (askAgain)
            Ask(page, "瀏覽器");
        _taskbar.Answers[0].SetResult(true);
        Ui.Until(() => Rows(page)[0] == "瀏覽器：已放到工作列/沒有", "晚到的成功");
        if (askAgain)
        {
            Assert.Equal("通訊：/不能按", Rows(page)[1]);
            Answer(page, false);
            Ui.Until(() => Rows(page)[1] == "通訊：/可以按", "第二次結束");
            Assert.Equal("瀏覽器：已放到工作列/沒有", Rows(page)[0]);
        }
    });

    [Fact]
    public void Groups_that_are_already_there_are_shown_and_unknown_ones_can_be_asked_after_five_seconds()
    {
        // 通訊一直沒有回來，工作每次都回不知道。
        _find["browser"] = () => Task.FromResult(PinState.Pinned);
        _find["chat"] = () => new TaskCompletionSource<PinState>().Task;
        _find["work"] = () => Task.FromResult(PinState.Unknown);
        OnTaskbarStep((page, _) =>
        {
            Assert.Equal(["瀏覽器：已放到工作列/沒有", "通訊：檢查中…/不能按", "工作：檢查中…/不能按"], Rows(page));
            _clock.Advance(TimeSpan.FromSeconds(4.9));
            Assert.Equal(["瀏覽器：已放到工作列/沒有", "通訊：檢查中…/不能按", "工作：檢查中…/不能按"], Rows(page));

            _clock.Advance(TimeSpan.FromSeconds(0.4));

            Assert.Equal(["瀏覽器：已放到工作列/沒有", "通訊：/可以按", "工作：/可以按"], Rows(page));
        });
    }

    [Fact]
    public void A_state_that_is_found_late_is_used()
    {
        var found = PinState.Unknown;
        _find["work"] = () => Task.FromResult(found);
        OnTaskbarStep((page, _) =>
        {
            _clock.Advance(TimeSpan.FromSeconds(2));
            Assert.Equal("工作：檢查中…/不能按", Rows(page)[2]);
            found = PinState.Pinned;
            _clock.Advance(TimeSpan.FromSeconds(0.3));
            Assert.Equal("工作：已放到工作列/沒有", Rows(page)[2]);
        });
    }

    [Theory]
    [InlineData(false, true)]
    [InlineData(true, false)]
    public void Without_support_or_a_start_menu_the_folder_is_shown_instead(bool supported, bool startMenu)
    {
        _taskbar.IsSupported = supported;
        OnTaskbarStep((page, _) =>
        {
            Assert.Equal(SecondStep, Reads(page));
            Assert.Equal(
                "按「打開資料夾」，在每個群組的捷徑上按 Shift + 右鍵，選「釘選到工作列」。現在不想放的話直接按「下一步」，之後再做。", Find<TextBlock>(page, "Hint").Text);
            var open = Find<Button>(page, "OpenFolder");
            Assert.Equal((Visibility.Visible, "打開資料夾"), (open.Visibility, open.Content));
            Assert.Equal(Visibility.Collapsed, Find<ScrollViewer>(page, "GroupScroll").Visibility);

            SettingsScreen.Click(Next(page));
            Assert.Equal(ThirdStep, Reads(page));
            Assert.Empty(_taskbar.Requested);
        }, startMenu);
    }

    [Fact]
    public void The_step_can_be_skipped_while_windows_is_asking() => OnTaskbarStep((page, _) =>
    {
        Ask(page, "瀏覽器");

        SettingsScreen.Click(Next(page));

        Assert.Equal(ThirdStep, Reads(page));
        Answer(page, true);
        Assert.Equal("", Problem(page));
    });
}
