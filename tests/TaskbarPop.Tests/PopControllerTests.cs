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
                    _calls.Add($"啟動 {item.Name}");
                    return new LaunchResult(LaunchOutcome.Started);
                },
                () => shift);
        }

        public PopController Controller { get; }

        public TaskCompletionSource<WindowSearch> Search { get; } = new();

        /// <summary>每次查詢時還不知道身分的項目。</summary>
        public List<PopItem[]> Searched { get; } = [];

        public FanWindow Create() => Controller.CreateWindow(Group, Anchor, 0, null, Controller.FindRunningAsync(Group.Items));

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

    /* ---------- 真的查詢與切換 ---------- */

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void Search_brings_the_identities_found_before_it_was_stopped(bool stopped) => Ui.Run(() =>
    {
        var item = new PopItem("程式", null, @"C:\X\程式.exe");

        var search = WindowSwitcher.SearchAsync([item], new CancellationToken(stopped));
        Ui.Until(() => search.IsCompleted, "查詢完成");

        KeyValuePair<PopItem, AppIdentity>[] all = [KeyValuePair.Create(item, new AppIdentity(null, item.Path, IsPath: true))];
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
