using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

/// <summary>不放真的圖示，也不打開選單：打開選單會搶走使用者的前景。</summary>
// 會改 TASKBARPOP_HOME，不能和其他用到它的測試同時跑。
[Collection(AppPaths.HomeVariable)]
public class TrayIconTests
{
    private static readonly TimeSpan RetryDelay = TimeSpan.FromSeconds(2);

    [Theory]
    [InlineData(null, null, true)]
    [InlineData(null, "0", true)]
    [InlineData(@"%USERPROFILE%\.TaskbarPop\", null, true)]
    [InlineData(@"%TEMP%\taskbarpop-test", null, false)]
    [InlineData(@"%TEMP%\taskbarpop-test", "", false)]
    [InlineData(@"%TEMP%\taskbarpop-test", "0", false)]
    [InlineData(@"%TEMP%\taskbarpop-test", "1", true)]
    public void Icon_is_shown_with_the_default_home_or_when_asked(string? home, string? tray, bool shown)
    {
        var before = (Environment.GetEnvironmentVariable(AppPaths.HomeVariable), Environment.GetEnvironmentVariable(AppPaths.TrayVariable));
        try
        {
            Environment.SetEnvironmentVariable(AppPaths.HomeVariable, home is null ? null : Environment.ExpandEnvironmentVariables(home));
            Environment.SetEnvironmentVariable(AppPaths.TrayVariable, tray);

            Assert.Equal(shown, AppPaths.ShowsTrayIcon);
        }
        finally
        {
            Environment.SetEnvironmentVariable(AppPaths.HomeVariable, before.Item1);
            Environment.SetEnvironmentVariable(AppPaths.TrayVariable, before.Item2);
        }
    }

    [Theory]
    [InlineData(0x400, "設定")]
    [InlineData(0x401, "設定")]
    [InlineData(0x7B, "選單 -5,1070")]
    [InlineData(0x202, "")]
    [InlineData(0x200, "")]
    public void Only_selecting_and_the_context_menu_do_something(int notification, string expected) => Ui.Run(() =>
    {
        var tray = new TrayIcon(_ => new FakeShell(), Inline, new FakeClock());
        var events = new List<string>();
        tray.SettingsRequested += () => events.Add("設定");
        tray.MenuRequested += at => events.Add($"選單 {at.X},{at.Y}");

        // 高位是圖示的編號，座標的高位是 Y。
        SendMessage(tray.Handle, TrayIcon.CallbackMessage, (1070 << 16) | 0xFFFB, (1 << 16) | notification);

        Assert.Equal(expected, string.Join("、", events));
    });

    [Theory]
    // 滑鼠在圖示上：就在滑鼠旁邊。
    [InlineData(110, 1050, 110, 1050, 110, 1050)]
    // 用鍵盤打開：滑鼠在別處，送來的是圖示的左上角。
    [InlineData(500, 300, 100, 1040, 100, 1040)]
    // 送來的位置和圖示無關：以滑鼠為準。
    [InlineData(500, 300, 0, 0, 500, 300)]
    public void Menu_opens_at_the_mouse_or_at_the_icon_for_the_keyboard(
        double cursorX, double cursorY, double anchorX, double anchorY, double x, double y)
    {
        var (cursor, anchor) = (new Point(cursorX, cursorY), new Point(anchorX, anchorY));

        Assert.Equal(new Point(x, y), TrayIcon.MenuPosition(cursor, anchor, new Rect(100, 1040, 24, 40)));
        Assert.Equal(cursor, TrayIcon.MenuPosition(cursor, anchor, null));
    }

    [Theory]
    [InlineData(true, 0xFB)]
    [InlineData(false, 0x2C)]
    public void Menu_has_settings_and_exit_in_the_theme_colour(bool light, byte plate) => Sta.Run(() =>
    {
        var clicked = new List<string>();
        var menu = PopMenu.CreateForTray(new PopTheme(light, Colors.Blue), () => clicked.Add("設定"), () => clicked.Add("結束"));
        var items = menu.Items.Cast<MenuItem>().ToList();

        Assert.Equal(["設定…", "結束"], items.Select(i => (string)i.Header));
        menu.ApplyTemplate();
        var border = (Border)VisualTreeHelper.GetChild(menu, 0);
        Assert.Equal(Color.FromRgb(plate, plate, plate), ((SolidColorBrush)border.Background).Color);

        items[0].RaiseEvent(new RoutedEventArgs(MenuItem.ClickEvent));
        Assert.Equal(["設定"], clicked);
        items[1].RaiseEvent(new RoutedEventArgs(MenuItem.ClickEvent));
        Assert.Equal(["設定", "結束"], clicked);
    });

    [Fact]
    public void Only_the_style_menu_keeps_room_for_a_check() => Sta.Run(() =>
    {
        var theme = new PopTheme(true, Colors.Blue);

        Assert.Equal([Visibility.Collapsed, Visibility.Collapsed], Checks(PopMenu.CreateForTray(theme, () => { }, () => { })));
        Assert.Equal([Visibility.Hidden, Visibility.Visible, Visibility.Hidden, Visibility.Hidden],
            Checks(PopMenu.Create(PopStyle.Fan, theme, _ => { }, () => { })));

        static IEnumerable<Visibility> Checks(ContextMenu menu) => [.. menu.Items.OfType<MenuItem>().Select(item =>
        {
            item.ApplyTemplate();
            return ((UIElement)item.Template.FindName("Check", item)).Visibility;
        })];
    });

    [Fact]
    public void Tray_menu_has_no_room_for_checks_or_keys() => Sta.Run(() =>
    {
        var menu = PopMenu.CreateForTray(new PopTheme(true, Colors.Blue), () => { }, () => { });
        menu.Measure(new Size(1000, 1000));

        var items = menu.Items.Cast<MenuItem>().ToList();
        Assert.Equal(2, items.Count);
        foreach (var item in items)
        {
            // 左右留白 30、上下留白 12。
            var text = SettingsScreen.All<ContentPresenter>(item).Single().DesiredSize;
            Assert.Equal(text.Width + 30, item.DesiredSize.Width, 0.01);
            Assert.Equal(text.Height + 12, item.DesiredSize.Height, 0.01);
        }
        // 選單的框線與留白共 10。
        Assert.Equal(items.Max(i => i.DesiredSize.Width) + 10, menu.DesiredSize.Width, 0.01);
        Assert.Equal(items.Sum(i => i.DesiredSize.Height) + 10, menu.DesiredSize.Height, 0.01);
    });

    [Fact]
    public void Placing_retries_every_two_seconds_until_it_works() => Ui.Run(() =>
    {
        var (clock, shell) = (new FakeClock(), new FakeShell { Failures = 2 });
        var tray = new TrayIcon(_ => shell, Inline, clock);

        tray.Place();
        Assert.Equal(1, shell.Attempts);
        clock.Advance(RetryDelay - TimeSpan.FromMilliseconds(100));
        Assert.Equal(1, shell.Attempts);
        clock.Advance(TimeSpan.FromMilliseconds(100));
        Assert.Equal((2, 0), (shell.Attempts, shell.Icons));
        clock.Advance(RetryDelay);
        Assert.Equal((3, 1), (shell.Attempts, shell.Icons));

        clock.Advance(RetryDelay * 5);
        Assert.Equal((3, 1), (shell.Attempts, shell.Icons));
    });

    [Fact]
    public void Placing_gives_up_after_thirty_attempts_until_the_taskbar_is_created_again() => Ui.Run(() =>
    {
        var (clock, shell) = (new FakeClock(), new FakeShell { Failures = int.MaxValue });
        var tray = new TrayIcon(_ => shell, Inline, clock);

        tray.Place();
        clock.Advance(RetryDelay * 28);
        Assert.Equal(29, shell.Attempts);
        clock.Advance(RetryDelay * 10);
        Assert.Equal(30, shell.Attempts);

        SendMessage(tray.Handle, TaskbarCreated, 0, 0);
        clock.Advance(RetryDelay * 40);
        Assert.Equal((60, 0), (shell.Attempts, shell.Icons));
    });

    [Fact]
    public void An_icon_without_the_new_message_format_is_removed_and_tried_again() => Ui.Run(() =>
    {
        var (clock, shell) = (new FakeClock(), new FakeShell { VersionFailures = 1 });
        var tray = new TrayIcon(_ => shell, Inline, clock);

        tray.Place();
        Assert.Equal((1, 0), (shell.Attempts, shell.Icons));
        clock.Advance(RetryDelay);
        Assert.Equal((2, 1), (shell.Attempts, shell.Icons));
    });

    [Fact]
    public void There_is_still_one_icon_after_the_taskbar_is_created_again() => Ui.Run(() =>
    {
        var (clock, shell) = (new FakeClock(), new FakeShell());
        var tray = new TrayIcon(_ => shell, Inline, clock);
        tray.Place();
        Assert.Equal((1, 1), (shell.Attempts, shell.Icons));

        // 圖示還在（縮放改變），或已經被清掉（檔案總管重新啟動）。
        SendMessage(tray.Handle, TaskbarCreated, 0, 0);
        Assert.Equal((2, 1), (shell.Attempts, shell.Icons));
        shell.Icons = 0;
        SendMessage(tray.Handle, TaskbarCreated, 0, 0);
        Assert.Equal((3, 1), (shell.Attempts, shell.Icons));

        clock.Advance(RetryDelay * 5);
        Assert.Equal((3, 1), (shell.Attempts, shell.Icons));
    });

    [Fact]
    public void Removed_icon_never_comes_back() => Ui.Run(() =>
    {
        var (clock, shell) = (new FakeClock(), new FakeShell());
        var tray = new TrayIcon(_ => shell, Inline, clock);
        tray.Place();

        Assert.True(tray.RemoveAsync().IsCompletedSuccessfully);
        Assert.Equal((1, 0), (shell.Attempts, shell.Icons));
        SendMessage(tray.Handle, TaskbarCreated, 0, 0);
        clock.Advance(RetryDelay * 5);
        Assert.Equal((1, 0), (shell.Attempts, shell.Icons));
    });

    [Fact]
    public void Removing_stops_the_retries() => Ui.Run(() =>
    {
        var (clock, shell) = (new FakeClock(), new FakeShell { Failures = 1 });
        var tray = new TrayIcon(_ => shell, Inline, clock);
        tray.Place();

        Assert.True(tray.RemoveAsync().IsCompletedSuccessfully);
        clock.Advance(RetryDelay * 5);
        Assert.Equal((1, 0), (shell.Attempts, shell.Icons));
    });

    [Fact]
    public void Removing_waits_at_most_one_second() => Ui.Run(() =>
    {
        var clock = new FakeClock();
        var tray = new TrayIcon(_ => new FakeShell(), _ => new TaskCompletionSource().Task, clock);

        var removing = tray.RemoveAsync();
        clock.Advance(TimeSpan.FromMilliseconds(900));
        Assert.False(removing.IsCompleted);
        clock.Advance(TimeSpan.FromMilliseconds(100));
        Assert.True(removing.IsCompletedSuccessfully);
    });

    private static readonly int TaskbarCreated = NativeMethods.RegisterWindowMessage("TaskbarCreated");

    private static Task Inline(Action work)
    {
        work();
        return Task.CompletedTask;
    }

    [DllImport("user32.dll", EntryPoint = "SendMessageW")]
    private static extern nint SendMessage(nint window, int message, nint wParam, nint lParam);

    /// <summary>和檔案總管一樣，同一個圖示不能放兩次。</summary>
    private sealed class FakeShell : ITrayShell
    {
        public int Failures { get; init; }
        public int VersionFailures { get; init; }
        public int Attempts { get; private set; }
        public int Icons { get; set; }

        private int _versions;

        public bool Add()
        {
            if (++Attempts <= Failures || Icons > 0)
                return false;
            Icons++;
            return true;
        }

        public bool UseVersion4() => ++_versions > VersionFailures;

        public void Delete() => Icons = 0;

        public void Focus() => throw new InvalidOperationException("沒有打開選單，不該還焦點");

        public Rect? Bounds() => null;
    }
}
