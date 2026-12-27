using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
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

    private static FanWindow Create(RunningChoice whenRunning = RunningChoice.Switch, bool shift = false, bool animate = false)
    {
        PopIcon icon = new(TestImages.Solid(Colors.Red), false);
        var settings = new PopSettings(PopStyle.Circle, PopFeel.Soft, WhenRunning: whenRunning);
        return new FanWindow(new PopGroup("dev", "開發", [A, B]), [icon, icon], settings,
            new PopTheme(false, Colors.Blue), Anchor, animate, requested: 0, () => shift);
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
}
