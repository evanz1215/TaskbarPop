using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Interop;
using TaskbarPop.Core;
using TaskbarPop.Shell;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

// 會改 TASKBARPOP_HOME，不能和其他用到它的測試同時跑。
[Collection(AppPaths.HomeVariable)]
public class PopControllerTests
{
    [Fact]
    public void Choosing_a_style_keeps_the_feel_and_unknown_settings() => Sta.Run(() =>
    {
        using var temp = new TempFolder();
        var before = Environment.GetEnvironmentVariable(AppPaths.HomeVariable);
        try
        {
            Environment.SetEnvironmentVariable(AppPaths.HomeVariable, temp.Path);
            File.WriteAllText(temp.File("settings.json"), """{ "feel": "bouncy", "style": "circle", "note": { "字": [1, 2.0] } }""");
            var messages = new List<string>();

            new PopController(messages.Add).SaveStyle(PopStyle.Fan);

            Assert.Empty(messages);
            Assert.Equal("""{ "feel": "bouncy", "style": "fan", "note": { "字": [1, 2.0] } }""" + "\n", File.ReadAllText(temp.File("settings.json")));
        }
        finally
        {
            Environment.SetEnvironmentVariable(AppPaths.HomeVariable, before);
        }
    });

    /* ---------- 點開著的 App：視窗都沒有顯示，查詢、切換與啟動都是替身 ---------- */

    private static readonly PopItem A = new("甲", "TaskbarPop.Tests.A", null);
    private static readonly PopItem B = new("乙", "TaskbarPop.Tests.B", null);
    private static readonly PopGroup Group = new("dev", "開發", [A, B]);

    private static readonly PopAnchor Anchor = PopAnchor.FromCursor(
        new Point(1000, 1400), new ScreenInfo(new Rect(0, 0, 2560, 1440), new Rect(0, 0, 2560, 1392), 1, 8.33));

    /// <summary>甲開著，視窗是 11；乙沒有開。</summary>
    private static readonly WindowSearch OnlyA = new(
        [new OpenWindow(99, "別的", null), new OpenWindow(11, A.AppId, null)],
        new Dictionary<PopItem, AppIdentity> { [A] = new(A.AppId, null), [B] = new(B.AppId, null) });

    private sealed class Pop
    {
        private readonly List<string> _calls = [];

        public Pop(bool canSwitch = true, bool shift = false)
        {
            Controller = new PopController(
                text => _calls.Add($"訊息 {text}"),
                (items, _) =>
                {
                    Searched.Add([.. items]);
                    return Search.Task;
                },
                window =>
                {
                    _calls.Add($"切換 {window}");
                    return canSwitch;
                },
                item =>
                {
                    _calls.Add($"{(item.IsAdmin ? "管理員" : "啟動")} {item.Name}");
                    return new LaunchResult(LaunchOutcome.Started);
                },
                () => shift);
        }

        public PopController Controller { get; }

        /// <summary>接下來的查詢會得到的結果。</summary>
        public TaskCompletionSource<WindowSearch> Search { get; set; } = new();

        /// <summary>每次查詢時還不知道身分的項目。</summary>
        public List<PopItem[]> Searched { get; } = [];

        public FanWindow Create() => Controller.CreateWindow(Group, Anchor, 0, null, Controller.FindRunningAsync(Group.Items));

        /// <summary>展開再關掉，傳回哪些項目有小點。</summary>
        public bool[] DotsOnce()
        {
            var window = Create();
            Ui.Settle();
            var dots = Dots(window);
            window.Close();
            return dots;
        }

        /// <summary>
        /// 閒置一次。要先展開過，圖示都載入了才會直接開始查詢；查詢開始後就叫停，不做預演，所以不會開視窗。
        /// </summary>
        public Task Rest()
        {
            var preparing = Controller.PrepareAsync([Group]);
            Controller.Abandon();
            return preparing;
        }

        /// <summary>點一下，等到全部做完，傳回依序叫了哪些替身。</summary>
        public string[] Click(FanWindow window, int index)
        {
            var idle = false;
            Controller.Idle += () => idle = true;
            Items(window)[index].RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
            // 沒有顯示的視窗不等動畫；啟動還沒做完就不會是閒置。
            window.Close();
            Ui.Until(() => idle, "切換或啟動做完");
            return [.. _calls];
        }
    }

    private static void Run(string settings, Action action) => Ui.Run(() =>
    {
        using var temp = new TempFolder();
        using var home = new TestHome(temp);
        File.WriteAllText(AppPaths.SettingsFile, settings);
        action();
    });

    private static IReadOnlyList<FanItem> Items(FanWindow window) => ((FanView)window.Content).Items;

    private static bool[] Dots(FanWindow window) => [.. Items(window).Select(i => i.IsRunning)];

    [Theory]
    [InlineData("{}", true, false, 0, "切換 11")]
    [InlineData("{}", true, false, 1, "啟動 乙")]
    [InlineData("{}", true, true, 0, "啟動 甲")]
    [InlineData("{}", false, false, 0, "切換 11, 啟動 甲")]
    [InlineData("""{ "whenRunning": "switch" }""", true, false, 0, "切換 11")]
    [InlineData("""{ "whenRunning": "launch" }""", true, false, 0, "啟動 甲")]
    [InlineData("""{ "whenRunning": "launch" }""", true, true, 0, "啟動 甲")]
    public void Running_app_is_switched_to_and_everything_else_is_launched(
        string settings, bool canSwitch, bool shift, int index, string expected) => Run(settings, () =>
    {
        var pop = new Pop(canSwitch, shift);
        pop.Search.SetResult(OnlyA);
        var window = pop.Create();
        Ui.Settle();

        Assert.Equal([true, false], Dots(window));
        Assert.Equal(expected.Split(", "), pop.Click(window, index));
    });

    [Fact]
    public void Group_is_open_until_its_window_is_closed() => Run("{}", () =>
    {
        var pop = new Pop();
        Assert.False(pop.Controller.IsGroupOpen);

        var window = pop.Create();
        Assert.True(pop.Controller.IsGroupOpen);

        window.Close();
        Assert.False(pop.Controller.IsGroupOpen);
    });

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Changing_the_style_while_open_keeps_the_dots_and_the_switching(bool resultFirst) => Run("{}", () =>
    {
        var pop = new Pop();
        var window = pop.Create();
        if (resultFirst)
            pop.Search.SetResult(OnlyA);
        Ui.Settle();
        Assert.Equal([resultFirst, false], Dots(window));

        var before = window.Content;
        ((MenuItem)Items(window)[0].ContextMenu.Items[1]!).IsChecked = true;
        Ui.Settle();
        Assert.NotSame(before, window.Content);
        Assert.Equal(PopStyle.Fan, PopSettings.Load(AppPaths.SettingsFile).Style);
        if (!resultFirst)
            pop.Search.SetResult(OnlyA);
        Ui.Settle();

        Assert.Equal([true, false], Dots(window));
        Assert.Equal(["切換 11"], pop.Click(window, 0));
    });

    [Fact]
    public void App_is_launched_when_the_result_is_not_there_yet() => Run("{}", () =>
    {
        var pop = new Pop();
        var window = pop.Create();

        Assert.Equal(["啟動 甲"], pop.Click(window, 0));

        pop.Search.SetResult(OnlyA);
        Ui.Settle();
        Assert.Equal([false, false], Dots(window));
    });

    [Fact]
    public void Failed_search_is_logged_and_counts_as_nothing_open() => Run("{}", () =>
    {
        var pop = new Pop();
        pop.Search.SetException(new InvalidOperationException("查不到視窗"));
        var window = pop.Create();
        Ui.Settle();

        Assert.Contains("查不到視窗", TestHome.ErrorLog);
        Assert.Equal([false, false], Dots(window));
        Assert.Equal(["啟動 甲"], pop.Click(window, 0));
    });

    [Fact]
    public void Identities_are_looked_up_once_until_the_groups_change() => Run("{}", () =>
    {
        var pop = new Pop();
        pop.Search.SetResult(OnlyA);

        for (var i = 0; i < 2; i++)
        {
            var running = pop.Controller.FindRunningAsync(Group.Items);
            Ui.Until(() => running.IsCompleted, "查詢完成");
            Assert.Equal([KeyValuePair.Create(A, (nint)11)], running.Result);
        }
        pop.Controller.ForgetIcons();
        _ = pop.Controller.FindRunningAsync(Group.Items);

        Assert.Equal([[A, B], [], [A, B]], pop.Searched);
    });

    /// <summary>甲的視窗 11 開著，這次查到的身分只有 identities。</summary>
    private static TaskCompletionSource<WindowSearch> Found(params (PopItem Item, AppIdentity Identity)[] identities)
    {
        var search = new TaskCompletionSource<WindowSearch>();
        search.SetResult(OnlyA with { Identities = identities.ToDictionary(i => i.Item, i => i.Identity) });
        return search;
    }

    private static readonly AppIdentity NotFound = new(null, null, NotFound: true);

    [Fact]
    public void Item_that_was_not_found_is_looked_up_again_when_idle_but_not_when_opening() => Run("{}", () =>
    {
        var pop = new Pop { Search = Found((A, NotFound), (B, new(B.AppId, null))) };
        Assert.Equal([false, false], pop.DotsOnce());
        pop.Search = Found();
        Assert.Equal([false, false], pop.DotsOnce());
        Assert.Equal([[A, B], []], pop.Searched);

        pop.Search = Found((A, new(A.AppId, null)));
        var resting = pop.Rest();
        Ui.Until(() => resting.IsCompleted, "閒置時重查完");
        Assert.Equal([[A, B], [], [A]], pop.Searched);

        pop.Search = Found();
        Assert.Equal([true, false], pop.DotsOnce());
        Assert.Equal([[A, B], [], [A], []], pop.Searched);
    });

    [Fact]
    public void Nothing_is_looked_up_when_idle_once_everything_is_found() => Run("{}", () =>
    {
        var pop = new Pop { Search = Found((A, NotFound), (B, AppIdentity.None)) };
        pop.DotsOnce();
        pop.Search = Found((A, new(A.AppId, null)));

        for (var i = 0; i < 2; i++)
        {
            var resting = pop.Rest();
            Ui.Until(() => resting.IsCompleted, "閒置的工作做完");
        }

        Assert.Equal([[A, B], [A]], pop.Searched);
    });

    [Fact]
    public void Group_opened_during_the_second_lookup_does_not_wait_for_it() => Run("{}", () =>
    {
        var pop = new Pop { Search = Found((A, NotFound), (B, new(B.AppId, null))) };
        pop.DotsOnce();
        var slow = pop.Search = new();
        var resting = pop.Rest();

        pop.Search = Found();
        Assert.Equal([false, false], pop.DotsOnce());
        Assert.Equal([[A, B], [A], []], pop.Searched);
        Assert.False(resting.IsCompleted);

        slow.SetResult(OnlyA with { Identities = new Dictionary<PopItem, AppIdentity> { [A] = new(A.AppId, null) } });
        Ui.Until(() => resting.IsCompleted, "閒置時重查完");
        Assert.Equal([true, false], pop.DotsOnce());
    });

    /* ---------- 永遠以系統管理員身分執行 ---------- */

    private const string TwoApps = """
        { "groups": [ { "id": "dev", "name": "開發", "note": 1, "items": [
          { "name": "乙", "appId": "TaskbarPop.Tests.B" }, { "name": "甲", "appId": "TaskbarPop.Tests.A" } ] } ] }
        """;

    [Fact]
    public void Administrator_is_saved_for_the_same_app_even_if_it_moved() => Run("{}", () =>
    {
        File.WriteAllText(AppPaths.GroupsFile, TwoApps);
        var messages = new List<string>();

        Assert.True(new PopController(messages.Add).SaveAdmin("dev", A, true));

        Assert.Empty(messages);
        Assert.Equal([B, A with { IsAdmin = true }], GroupConfigLoader.Load(AppPaths.GroupsFile).Groups[0].Items);
    });

    [Theory]
    [InlineData(true, false, "甲", false, new[] { false, false })]
    [InlineData(false, true, "甲", false, new[] { false, false })]
    [InlineData(false, true, "甲", true, new[] { true, true })]
    [InlineData(false, false, "丙", true, new[] { false, true })]
    public void Administrator_changes_the_right_one_when_an_app_is_there_twice(
        bool first, bool second, string name, bool isAdmin, bool[] expected) => Run("{}", () =>
    {
        File.WriteAllText(AppPaths.GroupsFile, $$"""
            { "groups": [ { "id": "dev", "items": [
              { "name": "甲", "appId": "TaskbarPop.Tests.A", "admin": {{(first ? "true" : "false")}} },
              { "name": "丙", "appId": "TaskbarPop.Tests.A", "admin": {{(second ? "true" : "false")}} } ] } ] }
            """);

        Assert.True(new PopController(_ => { }).SaveAdmin("dev", A with { Name = name }, isAdmin));

        Assert.Equal(expected, GroupConfigLoader.Load(AppPaths.GroupsFile).Groups[0].Items.Select(i => i.IsAdmin));
    });

    [Theory]
    [InlineData("""{ "groups": [] }""", "設定檔在別處改過，已重新載入，剛才的改動沒有存。")]
    [InlineData("{ x", "沒有存下來：groups.json 第 1 行第 3 個字附近的格式有誤。")]
    public void Administrator_that_cannot_be_saved_says_why_and_leaves_the_file(string content, string expected) => Run("{}", () =>
    {
        File.WriteAllText(AppPaths.GroupsFile, content);
        var messages = new List<string>();

        Assert.False(new PopController(messages.Add).SaveAdmin("dev", A, true));

        Assert.Equal([expected], messages);
        Assert.Equal(content, File.ReadAllText(AppPaths.GroupsFile));
    });

    [Fact]
    public void Choosing_always_in_the_menu_saves_it_and_launches_with_it() => Run("{}", () =>
    {
        File.WriteAllText(AppPaths.GroupsFile, TwoApps);
        var pop = new Pop();
        pop.Search.SetResult(OnlyA with
        {
            Windows = [], Identities = new Dictionary<PopItem, AppIdentity> { [A] = new(A.AppId, null, CanRunAsAdmin: true), [B] = new(B.AppId, null) },
        });
        var window = pop.Create();
        Ui.Settle();
        // 存檔後設定檔變了，暫存的身分會清掉，展開中的選單不受影響。
        pop.Controller.ForgetIcons();

        window.PrepareMenu(A);
        var always = Items(window)[0].ContextMenu.Items.OfType<MenuItem>().Single(i => (string)i.Header == "永遠以系統管理員身分執行");
        always.IsChecked = true;
        Ui.Settle();

        Assert.True(GroupConfigLoader.Load(AppPaths.GroupsFile).Groups[0].Items[1].IsAdmin);
        Assert.Equal(["管理員 甲"], pop.Click(window, 0));
    });

    /* ---------- 真的查詢與切換 ---------- */

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void Search_brings_the_identities_found_before_it_was_stopped(bool stopped) => Ui.Run(() =>
    {
        var item = new PopItem("程式", null, @"C:\X\程式.exe");

        var search = WindowSwitcher.SearchAsync([item], new CancellationToken(stopped));
        Ui.Until(() => search.IsCompleted, "查詢完成");

        KeyValuePair<PopItem, AppIdentity>[] all = [KeyValuePair.Create(item, new AppIdentity(null, item.Path, IsPath: true, CanRunAsAdmin: true))];
        Assert.Equal(stopped ? [] : all, search.Result.Identities);
    });

    [Fact]
    public void Switching_to_a_closed_window_fails() => Sta.Run(() =>
    {
        var source = new HwndSource(new HwndSourceParameters("", 100, 100) { WindowStyle = 0 });
        var window = source.Handle;
        source.Dispose();

        Assert.False(WindowSwitcher.SwitchTo(window));
    });
}
