using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.Shell;

namespace TaskbarPop.Tests;

[Collection(AppPaths.HomeVariable)]
public sealed class InstallerTests : IDisposable
{
    private const string Groups = """
        { "groups": [ { "id": "dev", "name": "開發", "items": [ { "name": "檔案總管", "appId": "Microsoft.Windows.Explorer" } ] } ] }
        """;

    private readonly TempFolder _temp = new();
    private readonly TestHome _home;

    public InstallerTests() => _home = new TestHome(_temp);

    private string Exe => _temp.File(@"app\TaskbarPop.exe");

    public void Dispose()
    {
        _home.Dispose();
        _temp.Dispose();
    }

    private string[] Shortcuts() =>
        [.. Directory.GetFiles(AppPaths.ShortcutsFolder).Select(p => Path.GetFileName(p)).Order(StringComparer.Ordinal)];

    [Fact]
    public void After_the_first_install_nothing_is_written() => Sta.Run(() =>
    {
        Assert.Equal(0, Installer.AfterInstall(Exe));

        Assert.Equal([], Directory.GetFileSystemEntries(_temp.Path));
    });

    [Fact]
    public void After_an_update_the_shortcuts_are_made_again() => Sta.Run(() =>
    {
        File.WriteAllText(AppPaths.GroupsFile, Groups);

        Assert.Equal(0, Installer.AfterInstall(Exe));

        Assert.Equal(new[] { "TaskbarPop 設定.lnk", "開發.lnk" }.Order(StringComparer.Ordinal), Shortcuts());
        Assert.Equal(
            new ShortcutInfo(Exe, "--group dev", Path.GetDirectoryName(Exe)!, Path.Combine(AppPaths.IconsFolder, "dev.ico"), 0, "TaskbarPop.Group.dev"),
            ShortcutWriter.Read(Path.Combine(AppPaths.ShortcutsFolder, "開發.lnk")));
        Assert.Equal(Groups, File.ReadAllText(AppPaths.GroupsFile));
        Assert.Equal("", TestHome.ErrorLog);
    });

    [Fact]
    public void After_an_update_a_failure_is_only_logged() => Sta.Run(() =>
    {
        File.WriteAllText(AppPaths.GroupsFile, Groups);
        File.WriteAllText(AppPaths.ShortcutsFolder, "這裡應該是資料夾");

        Assert.Equal(0, Installer.AfterInstall(Exe));

        Assert.Contains("System.IO.IOException", TestHome.ErrorLog);
    });

    [Fact]
    public void After_an_update_a_settings_shortcut_that_cannot_be_written_is_only_logged() => Sta.Run(() =>
    {
        File.WriteAllText(AppPaths.GroupsFile, Groups);
        Directory.CreateDirectory(AppPaths.ShortcutsFolder);
        var taken = Path.Combine(AppPaths.ShortcutsFolder, "TaskbarPop 設定.lnk");
        File.WriteAllText(taken, "mine");

        Assert.Equal(0, Installer.AfterInstall(Exe));

        Assert.Contains("System.IO.IOException", TestHome.ErrorLog);
        Assert.Equal("mine", File.ReadAllText(taken));
        Assert.Equal(new[] { "TaskbarPop 設定.lnk", "開發.lnk" }.Order(StringComparer.Ordinal), Shortcuts());
    });

    [Fact]
    public void After_an_update_errors_in_the_groups_file_are_logged_and_no_shortcut_is_removed() => Sta.Run(() =>
    {
        File.WriteAllText(AppPaths.GroupsFile, Groups);
        Assert.Equal(0, Installer.AfterInstall(Exe));
        Assert.Equal("", TestHome.ErrorLog);
        // 原本的群組寫錯了 id，另外多一個正確的。
        File.WriteAllText(AppPaths.GroupsFile, """
            { "groups": [
              { "id": "DEV", "name": "開發", "items": [ { "name": "檔案總管", "appId": "Microsoft.Windows.Explorer" } ] },
              { "id": "chat", "name": "通訊", "items": [ { "name": "檔案總管", "appId": "Microsoft.Windows.Explorer" } ] }
            ] }
            """);

        Assert.Equal(0, Installer.AfterInstall(Exe));

        Assert.Contains("第 1 個群組的 id「DEV」不能用，只能是小寫英數字和連字號，最多 32 個字。", TestHome.ErrorLog);
        Assert.Equal(new[] { "TaskbarPop 設定.lnk", "通訊.lnk", "開發.lnk" }.Order(StringComparer.Ordinal), Shortcuts());
    });

    private string DesktopShortcut => _temp.File(@"desktop\TaskbarPop.lnk");

    [Fact]
    public void Desktop_shortcut_opens_the_program_without_arguments() => Sta.Run(() =>
    {
        Assert.Equal(0, Installer.AddToDesktop(Exe));

        Assert.Equal(
            new ShortcutInfo(Exe, "", Path.GetDirectoryName(Exe)!, "", 0, "TaskbarPop.Settings"),
            ShortcutWriter.Read(DesktopShortcut));
        Assert.Equal([_temp.File("desktop")], Directory.GetFileSystemEntries(_temp.Path));
        Assert.Equal([DesktopShortcut], Directory.GetFileSystemEntries(_temp.File("desktop")));
    });

    [Fact]
    public void Desktop_shortcut_of_another_copy_is_replaced() => Sta.Run(() =>
    {
        Assert.Equal(0, Installer.AddToDesktop(_temp.File(@"other\TaskbarPop.exe")));

        Assert.Equal(0, Installer.AddToDesktop(Exe));

        Assert.Equal(Exe, ShortcutWriter.Read(DesktopShortcut).Target);
        Assert.Equal("", TestHome.ErrorLog);
    });

    [Fact]
    public void Desktop_shortcut_does_not_replace_a_file_of_the_user() => Sta.Run(() =>
    {
        Directory.CreateDirectory(_temp.File("desktop"));
        File.WriteAllText(DesktopShortcut, "mine");

        Assert.Equal(1, Installer.AddToDesktop(Exe));

        Assert.Contains($"System.IO.IOException: 「{DesktopShortcut}」已經有別的捷徑，沒有覆寫。", TestHome.ErrorLog);
        Assert.Equal("mine", File.ReadAllText(DesktopShortcut));
    });

    [Fact]
    public void Desktop_shortcut_that_cannot_be_written_is_only_logged() => Sta.Run(() =>
    {
        File.WriteAllText(_temp.File("desktop"), "這裡應該是資料夾");

        Assert.Equal(1, Installer.AddToDesktop(Exe));

        Assert.Contains("System.IO.IOException", TestHome.ErrorLog);
    });
}
