using TaskbarPop.Core;

namespace TaskbarPop.Tests;

public class WindowMatchTests
{
    /* ---------- 視窗屬於哪個 App ---------- */

    private static readonly AppIdentity Edge = new("MSEdge", @"C:\E\msedge.exe");
    private static readonly AppIdentity Line = new("NAVER.LINE", @"C:\X\LineLauncher.exe");
    private static readonly AppIdentity PttStar = new(null, @"D:\P\PTTStar.exe", IsPath: true);

    private static bool Belongs(string? id, string? exe, AppIdentity app) => WindowMatch.Belongs(new OpenWindow(1, id, exe), app);

    [Fact]
    public void Window_with_the_app_id_belongs_whatever_the_case() =>
        Assert.True(Belongs("chrome", @"C:\G\chrome.exe", new AppIdentity("Chrome", null)));

    [Theory]
    [InlineData(@"C:\X\LineLauncher.exe")]
    [InlineData(@"c:\x\LINELAUNCHER.EXE")]
    public void Window_named_after_the_launch_target_belongs(string windowId) =>
        Assert.True(Belongs(windowId, @"C:\X\LINE.exe", Line));

    [Theory]
    [InlineData(@"D:\P\PTTStar.exe")]
    [InlineData(@"d:\p\pttstar.EXE")]
    public void Path_item_is_found_by_its_executable(string exe) =>
        Assert.True(Belongs("PTTStar.AppID.NoVersion", exe, PttStar));

    [Fact]
    public void Edge_web_app_is_not_edge()
    {
        Assert.False(Belongs("MSEdge._crx_abc", @"C:\E\msedge.exe", Edge));
        Assert.True(Belongs("MSEdge", @"C:\E\msedge.exe", Edge));
    }

    [Theory]
    [InlineData(null, false)]
    [InlineData(null, true)]
    [InlineData(@"C:\H\launcher.exe", false)]
    [InlineData(@"C:\H\launcher.exe", true)]
    public void Items_sharing_a_launcher_are_told_apart_only_by_id(string? windowId, bool isPath)
    {
        AppIdentity first = new("Game.1", @"C:\H\launcher.exe", HasArguments: true, isPath);
        AppIdentity second = new("Game.2", @"C:\H\launcher.exe", HasArguments: true, isPath);

        Assert.False(Belongs(windowId, @"C:\H\launcher.exe", first));
        Assert.False(Belongs(windowId, @"C:\H\launcher.exe", second));
        Assert.True(Belongs("Game.1", @"C:\H\launcher.exe", first));
        Assert.False(Belongs("Game.1", @"C:\H\launcher.exe", second));
    }

    [Theory]
    [InlineData(null, null)]
    [InlineData("", "")]
    [InlineData("Notepad", @"C:\W\notepad.exe")]
    public void Files_folders_and_urls_have_no_windows(string? windowId, string? exe) =>
        Assert.False(Belongs(windowId, exe, AppIdentity.None));

    [Fact]
    public void Executable_is_compared_for_an_app_id_only_when_the_window_has_no_id()
    {
        Assert.True(Belongs(null, @"c:\e\MSEDGE.exe", Edge));
        Assert.False(Belongs(null, @"C:\E\other.exe", Edge));
        Assert.False(Belongs("Other", @"C:\E\msedge.exe", Edge));
    }

    /* ---------- 會不會出現在工作列 ---------- */

    private static readonly WindowTraits Normal = new() { IsVisible = true };

    [Theory]
    [InlineData(0, false, true)]
    [InlineData(2, true, true)]
    [InlineData(2, false, false)]
    [InlineData(1, true, false)]
    [InlineData(3, true, false)]
    [InlineData(4, true, false)]
    public void Cloaked_windows_count_only_on_another_desktop(int cloak, bool hasDesktop, bool expected) =>
        Assert.Equal(expected, WindowMatch.IsOnTaskbar(Normal with { Cloak = cloak, HasDesktop = hasDesktop }));

    [Fact]
    public void Tool_owned_inactive_and_hidden_windows_do_not_count()
    {
        Assert.False(WindowMatch.IsOnTaskbar(Normal with { IsTool = true }));
        Assert.False(WindowMatch.IsOnTaskbar(Normal with { HasOwner = true }));
        Assert.False(WindowMatch.IsOnTaskbar(Normal with { IsNoActivate = true }));
        Assert.False(WindowMatch.IsOnTaskbar(Normal with { IsVisible = false }));
    }

    [Fact]
    public void Window_that_asks_for_the_taskbar_counts_unless_it_is_hidden()
    {
        var forced = Normal with { IsForced = true, HasOwner = true };

        Assert.True(WindowMatch.IsOnTaskbar(forced));
        Assert.False(WindowMatch.IsOnTaskbar(forced with { IsVisible = false }));
        Assert.False(WindowMatch.IsOnTaskbar(forced with { Cloak = 2 }));
    }

    /* ---------- 切換到哪一個視窗 ---------- */

    /// <summary>
    /// 視窗由前到後，用空格分開。第一個字母是 App；T 開頭是置頂視窗，TA 屬於 A，T1 屬於別的 App；後面加 - 是最小化。
    /// </summary>
    [Theory]
    [InlineData("A1 B1 A2", "B", "B1")]
    [InlineData("A1 B1 A2", "A", "A2")]
    [InlineData("A1 A2 A3", "A", "A3")]
    [InlineData("B1 A1 A2", "A", "A1")]
    [InlineData("T1 A1 A2", "A", "A2")]
    [InlineData("TA B1 A1", "A", "TA")]
    [InlineData("TA A1 B1", "A", "TA")]
    [InlineData("A1- A2-", "A", "A1-")]
    [InlineData("A1- B1 A2", "A", "A1-")]
    [InlineData("A1 A2-", "A", "A2-")]
    [InlineData("A1", "A", "A1")]
    [InlineData("A1 B1", "A", "A1")]
    [InlineData("TA", "A", "TA")]
    [InlineData("B1 T1", "A", null)]
    [InlineData("", "A", null)]
    public void Chosen_window(string frontToBack, string app, string? expected)
    {
        var names = frontToBack.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var windows = names.Select((name, index) => new OpenWindow(
            index, name.StartsWith("TA") ? "A" : name[..1], null, IsTopmost: name[0] == 'T', IsMinimized: name.EndsWith('-'))).ToList();

        var chosen = WindowMatch.Choose(windows, new AppIdentity(app, null));

        Assert.Equal(expected, chosen is null ? null : names[chosen.Handle]);
    }
}
