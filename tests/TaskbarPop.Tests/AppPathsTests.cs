using Microsoft.Win32;
using TaskbarPop.Core;

namespace TaskbarPop.Tests;

// 會改 TASKBARPOP_HOME，不能和其他用到它的測試同時跑。
[Collection(AppPaths.HomeVariable)]
public class AppPathsTests
{
    [Fact]
    public void Home_follows_environment_variable_and_falls_back_to_user_profile()
    {
        using var temp = new TempFolder();
        var before = Environment.GetEnvironmentVariable(AppPaths.HomeVariable);
        try
        {
            Environment.SetEnvironmentVariable(AppPaths.HomeVariable, temp.Path);
            Assert.Equal(temp.Path, AppPaths.Home);
            Assert.Equal(temp.File("groups.json"), AppPaths.GroupsFile);
            Assert.Equal(temp.File("settings.json"), AppPaths.SettingsFile);
            Assert.Equal(temp.File("updates"), AppPaths.UpdatesFolder);
            Assert.Equal(temp.File("app-old"), AppPaths.OldAppFolder);

            Environment.SetEnvironmentVariable(AppPaths.HomeVariable, null);
            var profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            Assert.Equal(Path.Combine(profile, ".taskbarpop"), AppPaths.Home);
        }
        finally
        {
            Environment.SetEnvironmentVariable(AppPaths.HomeVariable, before);
        }
    }

    [Theory]
    [InlineData(null, true)]
    [InlineData(@"%USERPROFILE%\.taskbarpop", true)]
    [InlineData(@"%USERPROFILE%\.TaskbarPop\", true)]
    [InlineData(@"%USERPROFILE%\x\..\.taskbarpop", true)]
    [InlineData(@"%USERPROFILE%\.taskbarpop2", false)]
    [InlineData(@"%USERPROFILE%\.taskbarpop\test", false)]
    [InlineData(@"%TEMP%\taskbarpop-test", false)]
    public void Real_start_menu_is_used_only_with_the_default_home(string? home, bool real)
    {
        var before = Environment.GetEnvironmentVariable(AppPaths.HomeVariable);
        try
        {
            Environment.SetEnvironmentVariable(AppPaths.HomeVariable, home is null ? null : Environment.ExpandEnvironmentVariables(home));

            var expected = real ? Environment.ExpandEnvironmentVariables(@"%APPDATA%\Microsoft\Windows\Start Menu\Programs\TaskbarPop") : null;
            Assert.Equal(expected, AppPaths.StartMenuFolder);
            Assert.Equal(expected, TaskbarPop.Settings.SettingsFiles.ForCurrentUser().StartMenu);
        }
        finally
        {
            Environment.SetEnvironmentVariable(AppPaths.HomeVariable, before);
        }
    }

    [Theory]
    [InlineData(null, @"%USERPROFILE%\.taskbarpop\app\TaskbarPop.exe", true)]
    [InlineData(@"%USERPROFILE%\.taskbarpop", @"%USERPROFILE%\.TaskbarPop\APP\taskbarpop.exe", true)]
    [InlineData(null, @"%USERPROFILE%\.taskbarpop\app-old\TaskbarPop.exe", false)]
    [InlineData(null, @"%USERPROFILE%\.taskbarpop\app\x\TaskbarPop.exe", false)]
    [InlineData(null, @"%USERPROFILE%\repos\TaskbarPop\bin\TaskbarPop.exe", false)]
    [InlineData(null, null, false)]
    [InlineData(@"%TEMP%\taskbarpop-test", @"%TEMP%\taskbarpop-test\app\TaskbarPop.exe", false)]
    [InlineData(@"%TEMP%\taskbarpop-test", @"%USERPROFILE%\.taskbarpop\app\TaskbarPop.exe", false)]
    public void Only_the_installed_app_in_the_default_home_can_update(string? home, string? exePath, bool expected)
    {
        var before = Environment.GetEnvironmentVariable(AppPaths.HomeVariable);
        try
        {
            Environment.SetEnvironmentVariable(AppPaths.HomeVariable, home is null ? null : Environment.ExpandEnvironmentVariables(home));

            Assert.Equal(expected, AppPaths.CanUpdateFrom(exePath is null ? null : Environment.ExpandEnvironmentVariables(exePath)));
        }
        finally
        {
            Environment.SetEnvironmentVariable(AppPaths.HomeVariable, before);
        }
    }

    [Theory]
    [InlineData(null, null)]
    [InlineData(" ", null)]
    [InlineData(@"%TEMP%\taskbarpop-test", @"%TEMP%\taskbarpop-test\desktop")]
    // 和開始功能表不同：指向預設的位置也算有設定。
    [InlineData(@"%USERPROFILE%\.taskbarpop", @"%USERPROFILE%\.taskbarpop\desktop")]
    public void Real_desktop_is_used_only_without_the_environment_variable(string? home, string? expected)
    {
        var before = Environment.GetEnvironmentVariable(AppPaths.HomeVariable);
        try
        {
            Environment.SetEnvironmentVariable(AppPaths.HomeVariable, home is null ? null : Environment.ExpandEnvironmentVariables(home));

            // 桌面搬到別的地方時，新的位置記在這個機碼。只比對路徑，不碰桌面。
            using var folders = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders");
            expected ??= Assert.IsType<string>(folders?.GetValue("Desktop"));
            // %TEMP% 可能是 RUNNER~1 這種短檔名。
            Assert.Equal(Path.GetFullPath(Environment.ExpandEnvironmentVariables(expected)), AppPaths.DesktopFolder, ignoreCase: true);
        }
        finally
        {
            Environment.SetEnvironmentVariable(AppPaths.HomeVariable, before);
        }
    }
}
