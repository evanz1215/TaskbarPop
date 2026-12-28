using System.ComponentModel;
using TaskbarPop.Core;
using TaskbarPop.Shell;

namespace TaskbarPop.Tests;

public class AppLauncherTests
{
    private const int FileNotFound = 2;

    [Fact]
    public void Missing_file_returns_message_with_windows_reason() => Sta.Run(() =>
        Assert.Equal(
            new LaunchResult(LaunchOutcome.Failed, $"打不開「不存在」：{new Win32Exception(FileNotFound).Message}"),
            AppLauncher.Launch(new PopItem("不存在", null, @"C:\taskbarpop-no-such-file.exe"))));

    [Fact]
    public void Unknown_app_id_returns_message() => Sta.Run(() =>
    {
        var result = AppLauncher.Launch(new PopItem("舊 App", "TaskbarPop.Tests.NoSuchApp", null));

        Assert.Equal(LaunchOutcome.Failed, result.Outcome);
        Assert.StartsWith("打不開「舊 App」：", result.Message);
    });

    [Fact]
    public void Declining_the_elevation_prompt_is_not_a_failure() =>
        Assert.Equal(
            new LaunchResult(LaunchOutcome.CancelledByUser),
            AppLauncher.ResultFor(new PopItem("需要權限", null, "a.exe"), new Win32Exception(1223)));

    // rundll32 不帶參數會立刻結束，也不會開視窗。
    [Fact]
    public void Successful_launch_has_no_message() => Sta.Run(() =>
        Assert.Equal(new LaunchResult(LaunchOutcome.Started), AppLauncher.Launch(new PopItem("rundll32", null, Path.Combine(Environment.SystemDirectory, "rundll32.exe")))));

    [Fact]
    public void App_id_starts_through_the_apps_folder()
    {
        var info = AppLauncher.StartInfoFor(new PopItem("Claude", "Claude_pzs8sxrjxfjjc!Claude", null));

        Assert.Equal(@"shell:AppsFolder\Claude_pzs8sxrjxfjjc!Claude", info.FileName);
        Assert.True(info.UseShellExecute);
        Assert.Equal(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), info.WorkingDirectory);
    }

    [Theory]
    [InlineData(false, "")]
    [InlineData(true, "runas")]
    public void Administrator_is_asked_for_only_when_wanted(bool isAdmin, string verb) =>
        Assert.Equal(verb, AppLauncher.StartInfoFor(new PopItem("終端機", "T!App", null, isAdmin)).Verb);

    [Fact]
    public void File_starts_in_its_own_folder()
    {
        using var temp = new TempFolder();
        File.WriteAllText(temp.File("a.txt"), "");

        var info = AppLauncher.StartInfoFor(new PopItem("a", null, temp.File("a.txt").Replace('\\', '/')));

        Assert.Equal(temp.File("a.txt"), info.FileName);
        Assert.Equal(temp.Path, info.WorkingDirectory);
    }

    [Fact]
    public void Url_is_passed_unchanged() =>
        Assert.Equal("https://example.com/a?b=c", AppLauncher.StartInfoFor(new PopItem("網站", null, "https://example.com/a?b=c")).FileName);
}
