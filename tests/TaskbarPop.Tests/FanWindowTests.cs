using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using TaskbarPop.Core;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

/// <summary>視窗都沒有顯示，直接觸發按鈕與選單。</summary>
public class FanWindowTests
{
    private static readonly PopItem A = new("甲", "A", null);
    private static readonly PopItem B = new("乙", "B", null);

    private static readonly PopAnchor Anchor = PopAnchor.FromCursor(
        new Point(1000, 1400), new ScreenInfo(new Rect(0, 0, 2560, 1440), new Rect(0, 0, 2560, 1392), 1, 8.33));

    private static readonly Dictionary<PopItem, nint> OnlyA = new() { [A] = 11 };

    private static FanWindow Create(RunningChoice whenRunning = RunningChoice.Switch, bool shift = false, bool animate = false,
        TimeProvider? clock = null, PopItem? first = null, Func<PopItem, bool, bool>? saveAdmin = null)
    {
        PopIcon icon = new(TestImages.Solid(Colors.Red), false);
        var settings = new PopSettings(PopStyle.Circle, PopFeel.Soft, WhenRunning: whenRunning);
        return new FanWindow(new PopGroup("dev", "開發", [first ?? A, B]), [icon, icon], settings,
            new PopTheme(false, Colors.Blue), Anchor, animate, requested: 0, () => shift, clock) { SaveAdmin = saveAdmin ?? ((_, _) => throw new InvalidOperationException("不該存檔")) };
    }

    private static IReadOnlyList<FanItem> Items(FanWindow window) => ((FanView)window.Content).Items;

    private static bool[] Dots(FanWindow window) => [.. Items(window).Select(i => i.IsRunning)];

    private static void Click(FanWindow window, int index) => Items(window)[index].RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));

    /// <summary>從右鍵選單換成扇形底板。</summary>
    private static void ChangeStyle(FanWindow window)
    {
        var before = window.Content;
        ((MenuItem)Items(window)[0].ContextMenu.Items[1]!).IsChecked = true;
        Ui.Settle();
        Assert.NotSame(before, window.Content);
    }

    /// <summary>在這個項目上打開選單會看到的內容；分隔線是 —，按鍵文字放在括號裡。</summary>
    private static string[] MenuOn(FanWindow window, PopItem item)
    {
        window.PrepareMenu(item);
        return [.. Items(window).Single(i => i.Item == item).ContextMenu.Items.Cast<object>().Select(i => i switch
        {
            MenuItem { InputGestureText: "" } command => (string)command.Header,
            MenuItem command => $"{command.Header}（{command.InputGestureText}）",
            _ => "—",
        })];
    }

    private static readonly string[] PlainMenu = ["圓形底", "扇形底板", "只有圖示", "—", "設定…"];
    private static readonly string[] MenuWithNewWindow = ["開新視窗（Shift + 點選）", "—", .. PlainMenu];

    /// <summary>在這個項目的選單選「開新視窗」。</summary>
    private static void ChooseNewWindow(FanWindow window, PopItem item)
    {
        Assert.Equal(MenuWithNewWindow, MenuOn(window, item));
        ((MenuItem)Items(window)[0].ContextMenu.Items[0]!).RaiseEvent(new RoutedEventArgs(MenuItem.ClickEvent));
    }

    /* ---------- 系統管理員身分 ---------- */

    private const string Once = "以系統管理員身分執行";
    private const string Always = "永遠以系統管理員身分執行";

    private static MenuItem Command(FanWindow window, string header) =>
        Items(window)[0].ContextMenu.Items.OfType<MenuItem>().Single(i => (string)i.Header == header);

    [Fact]
    public void Administrator_is_offered_only_for_apps_that_support_it() => Ui.Run(() =>
    {
        var window = Create();
        window.SetRunning(OnlyA);
        Assert.Equal(MenuWithNewWindow, MenuOn(window, A));

        window.SetElevatable(new HashSet<PopItem> { A, B });
        Assert.Equal(["開新視窗（Shift + 點選）", Once, Always, "—", .. PlainMenu], MenuOn(window, A));
        Assert.Equal([Once, Always, "—", .. PlainMenu], MenuOn(window, B));

        window.SetElevatable(new HashSet<PopItem> { A });
        Assert.Equal(PlainMenu, MenuOn(window, B));
    });

    [Fact]
    public void Running_once_as_administrator_launches_even_when_the_app_is_open() => Ui.Run(() =>
    {
        var window = Create();
        var chosen = new List<(PopItem, nint?)>();
        window.ItemChosen += (item, target) => chosen.Add((item, target));
        window.SetRunning(OnlyA);
        window.SetElevatable(new HashSet<PopItem> { A });

        window.PrepareMenu(A);
        Command(window, Once).RaiseEvent(new RoutedEventArgs(MenuItem.ClickEvent));

        Assert.Equal([(A with { IsAdmin = true }, (nint?)null)], chosen);
    });

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Always_applies_right_away_only_when_it_was_saved(bool saved) => Ui.Run(() =>
    {
        var asked = new List<(PopItem, bool)>();
        var window = Create(saveAdmin: (item, isAdmin) =>
        {
            asked.Add((item, isAdmin));
            return saved;
        });
        var chosen = new List<(PopItem, nint?)>();
        window.ItemChosen += (item, target) => chosen.Add((item, target));
        window.SetElevatable(new HashSet<PopItem> { A });

        window.PrepareMenu(A);
        Assert.False(Command(window, Always).IsChecked);
        Command(window, Always).IsChecked = true;
        Ui.Settle();

        Assert.Equal([(A, true)], asked);
        Assert.Equal(saved ? [Always, "—", .. PlainMenu] : [Once, Always, "—", .. PlainMenu], MenuOn(window, A));
        Assert.Equal(saved, Command(window, Always).IsChecked);
        // 準備選單只是顯示，不能又存一次。
        Assert.Single(asked);
        Click(window, 0);
        Assert.Equal([(A with { IsAdmin = saved }, (nint?)null)], chosen);
    });

    [Fact]
    public void Always_can_be_turned_off_even_if_the_app_does_not_support_it() => Ui.Run(() =>
    {
        var admin = A with { IsAdmin = true };
        var asked = new List<bool>();
        var window = Create(first: admin, saveAdmin: (_, isAdmin) =>
        {
            asked.Add(isAdmin);
            return true;
        });

        Assert.Equal([Always, "—", .. PlainMenu], MenuOn(window, admin));
        Assert.True(Command(window, Always).IsChecked);
        Command(window, Always).IsChecked = false;
        Ui.Settle();

        Assert.Equal([false], asked);
        Assert.Equal(PlainMenu, MenuOn(window, admin));
    });

    [Fact]
    public void App_that_always_runs_as_administrator_is_still_switched_to() => Ui.Run(() =>
    {
        var admin = A with { IsAdmin = true };
        var window = Create(first: admin);
        var chosen = new List<(PopItem, nint?)>();
        window.ItemChosen += (item, target) => chosen.Add((item, target));
        window.SetRunning(new Dictionary<PopItem, nint> { [admin] = 11 });

        Click(window, 0);

        Assert.Equal([(admin, (nint?)11)], chosen);
    });

    [Theory]
    [InlineData("Switch", false, 0, 11)]
    [InlineData("Switch", false, 1, null)]
    [InlineData("Switch", true, 0, null)]
    [InlineData("Launch", false, 0, null)]
    [InlineData("Launch", true, 0, null)]
    public void Chosen_app_comes_with_the_window_to_switch_to(string whenRunning, bool shift, int index, int? expected) => Ui.Run(() =>
    {
        var window = Create(Enum.Parse<RunningChoice>(whenRunning), shift);
        var chosen = new List<(PopItem, nint?)>();
        window.ItemChosen += (item, target) => chosen.Add((item, target));
        window.SetRunning(OnlyA);

        Assert.Equal([true, false], Dots(window));
        Click(window, index);

        Assert.Equal([(index == 0 ? A : B, (nint?)expected)], chosen);
    });

    [Fact]
    public void Dots_follow_the_latest_result() => Ui.Run(() =>
    {
        var window = Create();
        Assert.Equal([false, false], Dots(window));

        window.SetRunning(OnlyA);
        Assert.Equal([true, false], Dots(window));

        window.SetRunning(new Dictionary<PopItem, nint> { [B] = 22 });
        Assert.Equal([false, true], Dots(window));
    });

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Changing_the_style_keeps_the_dots_and_the_windows(bool resultFirst) => Ui.Run(() =>
    {
        var window = Create();
        var chosen = new List<(PopItem, nint?)>();
        window.ItemChosen += (item, target) => chosen.Add((item, target));

        if (resultFirst)
            window.SetRunning(OnlyA);
        ChangeStyle(window);
        if (!resultFirst)
            window.SetRunning(OnlyA);

        Assert.Equal([true, false], Dots(window));
        Click(window, 0);
        Assert.Equal([(A, (nint?)11)], chosen);
    });

    [Fact]
    public void Result_after_collapsing_is_ignored() => Ui.Run(() =>
    {
        var window = Create();
        window.Collapse();

        window.SetRunning(OnlyA);

        Assert.Equal([false, false], Dots(window));
    });

    // 視窗關掉之後，Windows 就不允許切換到別的視窗。
    [Fact]
    public void Choice_is_reported_while_the_window_is_still_there() => Ui.Run(() =>
    {
        var window = Create();
        var events = new List<string>();
        window.ItemChosen += (_, _) => events.Add($"選了，收合中 {window.IsCollapsing}");
        window.Closed += (_, _) => events.Add("關閉");

        Click(window, 0);

        Assert.Equal(["選了，收合中 True", "關閉"], events);
        Assert.True(window.Finished);
    });

    [Fact]
    public void Menu_offers_a_new_window_only_on_open_apps() => Ui.Run(() =>
    {
        var window = Create();
        Assert.Equal(PlainMenu, MenuOn(window, A));

        window.SetRunning(OnlyA);
        Assert.Equal(MenuWithNewWindow, MenuOn(window, A));
        Assert.Equal(MenuWithNewWindow, MenuOn(window, A));
        Assert.Equal(PlainMenu, MenuOn(window, B));
        Assert.Equal(PlainMenu, MenuOn(window, B));

        ChangeStyle(window);
        Assert.Equal(MenuWithNewWindow, MenuOn(window, A));
        Assert.Equal(PlainMenu, MenuOn(window, B));
    });

    [Fact]
    public void Menu_offers_no_new_window_when_every_click_launches() => Ui.Run(() =>
    {
        var window = Create(RunningChoice.Launch);
        window.SetRunning(OnlyA);

        Assert.Equal([true, false], Dots(window));
        Assert.Equal(PlainMenu, MenuOn(window, A));
    });

    [Fact]
    public void New_window_is_reported_once_while_the_window_is_still_there() => Ui.Run(() =>
    {
        var window = Create();
        var events = new List<string>();
        window.ItemChosen += (item, target) => events.Add($"{item.Name} {target?.ToString() ?? "啟動"}，收合中 {window.IsCollapsing}");
        window.Closed += (_, _) => events.Add("關閉");
        window.SetRunning(OnlyA);

        ChooseNewWindow(window, A);

        Assert.Equal(["甲 啟動，收合中 True", "關閉"], events);
        Assert.True(window.Finished);
    });

    [Fact]
    public void New_window_is_for_the_app_the_menu_was_last_opened_on() => Ui.Run(() =>
    {
        var window = Create();
        var chosen = new List<(PopItem, nint?)>();
        window.ItemChosen += (item, target) => chosen.Add((item, target));
        window.SetRunning(new Dictionary<PopItem, nint> { [A] = 11, [B] = 22 });

        Assert.Equal(MenuWithNewWindow, MenuOn(window, A));
        ChooseNewWindow(window, B);

        Assert.Equal([(B, (nint?)null)], chosen);
    });

    // 選單收起時視窗可能先因失焦開始收合；沒有動畫時已經關閉了。
    [Theory]
    [InlineData(true, "選了 甲")]
    [InlineData(false, "關閉、選了 甲")]
    public void New_window_still_counts_while_collapsing(bool animate, string expected) => Ui.Run(() =>
    {
        var window = Create(animate: animate);
        var events = new List<string>();
        window.ItemChosen += (item, target) => events.Add($"選了 {item.Name}{target}");
        window.Closed += (_, _) => events.Add("關閉");
        window.SetRunning(OnlyA);
        Assert.Equal(MenuWithNewWindow, MenuOn(window, A));

        window.Collapse();
        ((MenuItem)Items(window)[0].ContextMenu.Items[0]!).RaiseEvent(new RoutedEventArgs(MenuItem.ClickEvent));

        Assert.Equal(expected, string.Join("、", events));
        window.Close();
    });

    /* ---------- 中鍵 ---------- */

    private static void Press(FanWindow window, int index, MouseButton button = MouseButton.Middle)
    {
        Raise(window, index, button, UIElement.PreviewMouseDownEvent);
        Raise(window, index, button, UIElement.MouseDownEvent);
    }

    private static void Release(FanWindow window, int index, MouseButton button = MouseButton.Middle)
    {
        Raise(window, index, button, UIElement.PreviewMouseUpEvent);
        Raise(window, index, button, UIElement.MouseUpEvent);
    }

    private static void Raise(FanWindow window, int index, MouseButton button, RoutedEvent what) =>
        Items(window)[index].RaiseEvent(new MouseButtonEventArgs(InputManager.Current.PrimaryMouseDevice, 0, button) { RoutedEvent = what });

    /// <summary>依序記下通知與關閉。</summary>
    private static List<string> Record(FanWindow window)
    {
        var events = new List<string>();
        window.ItemChosen += (item, target) => events.Add($"{item.Name} {target?.ToString() ?? "啟動"}，收合中 {window.IsCollapsing}");
        window.Closed += (_, _) => events.Add("關閉");
        return events;
    }

    [Theory]
    [InlineData("Switch", false, 0, "甲")]
    [InlineData("Switch", false, 1, "乙")]
    [InlineData("Switch", true, 0, "甲")]
    [InlineData("Launch", false, 0, "甲")]
    public void Middle_click_launches_once_and_collapses(string whenRunning, bool shift, int index, string name) => Ui.Run(() =>
    {
        var window = Create(Enum.Parse<RunningChoice>(whenRunning), shift);
        var events = Record(window);
        window.SetRunning(OnlyA);

        Press(window, index);
        Assert.Empty(events);
        Release(window, index);

        Assert.Equal([$"{name} 啟動，收合中 True", "關閉"], events);
        Assert.True(window.Finished);
    });

    [Fact]
    public void Middle_button_released_on_another_app_does_nothing() => Ui.Run(() =>
    {
        var window = Create();
        var events = Record(window);
        window.SetRunning(OnlyA);

        Press(window, 0);
        Release(window, 1);
        // 上一次按的已經結束，不能留到下一次放開。
        Release(window, 0);
        Assert.Empty(events);
        Assert.False(window.IsCollapsing);

        // 在視窗外放開的收不到，之後用別的按鍵按過就不算了。
        Press(window, 0);
        Press(window, 1, MouseButton.Right);
        Release(window, 0);
        Assert.Empty(events);

        Press(window, 1);
        Release(window, 1);
        Assert.Equal(["乙 啟動，收合中 True", "關閉"], events);
    });

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Middle_click_is_ignored_while_collapsing(bool pressedBefore) => Ui.Run(() =>
    {
        var window = Create(animate: true);
        var events = Record(window);
        window.SetRunning(OnlyA);

        if (pressedBefore)
            Press(window, 0);
        window.Collapse();
        if (!pressedBefore)
            Press(window, 0);
        Release(window, 0);

        Assert.Empty(events);
        window.Close();
    });

    // 左鍵由按鈕自己的 Click 處理，右鍵打開選單，都不能走中鍵這條路。
    [Theory]
    [InlineData(MouseButton.Left)]
    [InlineData(MouseButton.Right)]
    [InlineData(MouseButton.XButton1)]
    public void Only_the_middle_button_launches_on_release(MouseButton button) => Ui.Run(() =>
    {
        var window = Create();
        var events = Record(window);
        window.SetRunning(OnlyA);

        Press(window, 0, button);
        Release(window, 0, button);
        Assert.Empty(events);

        Click(window, 0);
        Assert.Equal(["甲 11，收合中 True", "關閉"], events);
    });

    /* ---------- 停留提示 ---------- */

    private const string NewWindowHint = "按住 Shift 點可開新視窗";

    private static void Enter(FanWindow window, int index) => FanViewTests.Mouse(Items(window)[index], enter: true);

    private static void Leave(FanWindow window, int index) => FanViewTests.Mouse(Items(window)[index], enter: false);

    /// <summary>正在顯示的名稱與停留提示。</summary>
    private static string[] Shown(FanWindow window) => FanViewTests.TagTexts((FanView)window.Content);

    private static void Advance(FakeClock clock, int milliseconds) => clock.Advance(TimeSpan.FromMilliseconds(milliseconds));

    [Fact]
    public void Hint_appears_after_half_a_second_on_an_open_app() => Ui.Run(() =>
    {
        var clock = new FakeClock();
        var window = Create(clock: clock);
        window.SetRunning(OnlyA);

        Enter(window, 0);
        Assert.Equal(["甲"], Shown(window));
        Advance(clock, 499);
        Assert.Equal(["甲"], Shown(window));
        Advance(clock, 1);
        Assert.Equal(["甲", NewWindowHint], Shown(window));

        Leave(window, 0);
        Assert.Empty(Shown(window));
        Advance(clock, 1000);
        Assert.Empty(Shown(window));
    });

    [Fact]
    public void Moving_to_another_app_hides_the_hint_and_starts_over() => Ui.Run(() =>
    {
        var clock = new FakeClock();
        var window = Create(clock: clock);
        window.SetRunning(new Dictionary<PopItem, nint> { [A] = 11, [B] = 22 });

        // 還沒滿就換，前一個停留的時間不能算進來。
        Enter(window, 0);
        Advance(clock, 400);
        Leave(window, 0);
        Enter(window, 1);
        Advance(clock, 499);
        Assert.Equal(["乙"], Shown(window));
        Advance(clock, 1);
        Assert.Equal(["乙", NewWindowHint], Shown(window));

        Leave(window, 1);
        Enter(window, 0);
        Assert.Equal(["甲"], Shown(window));
        Advance(clock, 499);
        Assert.Equal(["甲"], Shown(window));
        Advance(clock, 1);
        Assert.Equal(["甲", NewWindowHint], Shown(window));
    });

    [Theory]
    [InlineData("Switch", 1, "乙")]
    [InlineData("Launch", 0, "甲")]
    public void No_hint_when_a_click_already_launches(string whenRunning, int index, string name) => Ui.Run(() =>
    {
        var clock = new FakeClock();
        var window = Create(Enum.Parse<RunningChoice>(whenRunning), clock: clock);
        window.SetRunning(OnlyA);

        Enter(window, index);
        Advance(clock, 1000);

        Assert.Equal([name], Shown(window));
    });

    [Fact]
    public void No_hint_when_only_the_keyboard_is_used() => Ui.Run(() =>
    {
        var clock = new FakeClock();
        var window = Create(clock: clock);
        window.SetRunning(OnlyA);

        ((FanView)window.Content).MoveFocus(1);
        Advance(clock, 1000);

        Assert.DoesNotContain(NewWindowHint, Shown(window));
    });

    [Fact]
    public void Hint_follows_a_dot_that_arrives_late() => Ui.Run(() =>
    {
        var clock = new FakeClock();
        var window = Create(clock: clock);
        Enter(window, 0);
        Advance(clock, 1000);
        Assert.Equal(["甲"], Shown(window));

        window.SetRunning(OnlyA);
        Assert.Equal(["甲", NewWindowHint], Shown(window));

        window.SetRunning(new Dictionary<PopItem, nint>());
        Assert.Equal(["甲"], Shown(window));
    });

    [Fact]
    public void Collapsing_hides_the_hint_at_once() => Ui.Run(() =>
    {
        var clock = new FakeClock();
        var window = Create(animate: true, clock: clock);
        window.SetRunning(OnlyA);
        Enter(window, 0);
        Advance(clock, 500);
        Assert.Equal(["甲", NewWindowHint], Shown(window));

        window.Collapse();
        Assert.Empty(Shown(window));
        Advance(clock, 1000);
        Assert.Empty(Shown(window));
        window.Close();
    });

    [Theory]
    [InlineData("離開")]
    [InlineData("收合")]
    [InlineData("關閉")]
    [InlineData("換風格")]
    public void Nothing_keeps_counting_after(string what) => Ui.Run(() =>
    {
        var clock = new CountingClock();
        var window = Create(animate: true, clock: clock);
        window.SetRunning(OnlyA);
        Enter(window, 0);
        Assert.Equal(1, clock.Running);

        switch (what)
        {
            case "離開": Leave(window, 0); break;
            case "收合": window.Collapse(); break;
            case "關閉": window.Close(); break;
            default: ChangeStyle(window); break;
        }

        Assert.Equal(0, clock.Running);
        window.Close();
    });

    /// <summary>不會響，只記有幾個計時器還沒停掉。</summary>
    private sealed class CountingClock : TimeProvider
    {
        public int Running { get; private set; }

        public override ITimer CreateTimer(TimerCallback callback, object? state, TimeSpan dueTime, TimeSpan period)
        {
            Running++;
            return new Timer(() => Running--);
        }

        private sealed class Timer(Action stopped) : ITimer
        {
            private Action? _stopped = stopped;

            public bool Change(TimeSpan dueTime, TimeSpan period) => true;

            public void Dispose() => Interlocked.Exchange(ref _stopped, null)?.Invoke();

            public ValueTask DisposeAsync()
            {
                Dispose();
                return ValueTask.CompletedTask;
            }
        }
    }

    /// <summary>換語言的測試不能和其他測試同時跑，所以自成一個類別。</summary>
    [Collection(TestLanguage.Collection)]
    public class HintLanguage
    {
        [Fact]
        public void Next_hint_uses_the_new_language_and_its_font()
        {
            using var language = new TestLanguage(LanguageChoice.ZhHant);
            Ui.Run(() =>
            {
                var clock = new FakeClock();
                var window = Create(clock: clock);
                window.SetRunning(OnlyA);
                var system = SystemFonts.MessageFontFamily.Source;

                Assert.Equal((NewWindowHint, system), NextHint());
                Texts.ReadChoice = () => LanguageChoice.Ja;
                Assert.Equal(("Shift + クリックで新しいウィンドウ", "Yu Gothic UI"), NextHint());
                Texts.ReadChoice = () => LanguageChoice.De;
                Assert.Equal(("Umschalt + Klick: neues Fenster", system), NextHint());

                (string, string) NextHint()
                {
                    Enter(window, 0);
                    Advance(clock, 500);
                    var hint = FanViewTests.TextOf(FanViewTests.Tags((FanView)window.Content)[1]);
                    Leave(window, 0);
                    return (hint.Text, hint.FontFamily.Source);
                }
            });
        }
    }
}
