using Microsoft.Win32;
using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.Shell;
using TaskbarPop.Update;

namespace TaskbarPop.Tests;

// 會改 TASKBARPOP_HOME，不能和其他用到它的測試同時跑。
[Collection(AppPaths.HomeVariable)]
public sealed class UninstallerTests : IDisposable
{
    private readonly TempFolder _temp = new();
    private readonly string _root = $@"Software\TaskbarPop-test-{Guid.NewGuid():N}";
    private readonly string? _before = Environment.GetEnvironmentVariable(AppPaths.HomeVariable);
    private readonly List<Exception> _errors = [];

    private string Shortcuts => _temp.File("shortcuts");
    private string Icons => _temp.File("icons");
    private UpdateFiles Updates => new(_temp.File("updates"), _temp.File("app-old"));
    private string StartMenu => _temp.File("start");
    private string Desktop => _temp.File("desktop");
    private string Exe => _temp.File(@"app\TaskbarPop.exe");
    private string OtherExe => _temp.File(@"other\TaskbarPop.exe");
    private string RunKey => $@"{_root}\Run";

    // 有設定這個變數時不能改自動啟動。位置都由參數傳入，所以不會用到真的使用者資料夾。
    public UninstallerTests() => Environment.SetEnvironmentVariable(AppPaths.HomeVariable, null);

    public void Dispose()
    {
        Environment.SetEnvironmentVariable(AppPaths.HomeVariable, _before);
        Registry.CurrentUser.DeleteSubKeyTree(_root, throwOnMissingSubKey: false);
        _temp.Dispose();
    }

    private AutoStart AutoStartOf(string exe) => new(RunKey, $@"{_root}\Approved", exe);

    private int Uninstall(Func<bool>? exit = null) =>
        Uninstaller.Run(exit ?? (() => true), Exe, Shortcuts, Icons, Updates, StartMenu, Desktop, AutoStartOf(Exe), _errors.Add);

    private void Install()
    {
        PopGroup[] groups = [new("dev", "開發", [new PopItem("檔案總管", "Microsoft.Windows.Explorer", null)])];
        var written = ShortcutWriter.Rebuild(groups, [], Exe, Shortcuts, Icons);
        ShortcutWriter.UpdateStartMenu(StartMenu, written, [], Exe, Icons, ["dev"]);
        ShortcutWriter.WriteSettings(Shortcuts, Exe);
        ShortcutWriter.WriteDesktop(Desktop, Exe);
    }

    private static string[] Names(string folder) =>
        [.. Directory.GetFiles(folder).Select(p => Path.GetFileName(p)).Order(StringComparer.Ordinal)];

    private object? RunValue()
    {
        using var key = Registry.CurrentUser.OpenSubKey(RunKey);
        return key?.GetValue(AutoStart.ValueName);
    }

    [Fact]
    public void Everything_it_made_is_removed() => Sta.Run(() =>
    {
        Install();
        AutoStartOf(Exe).TurnOn();
        // 群組刪除後留下的圖示。
        File.Copy(Path.Combine(Icons, "dev.ico"), Path.Combine(Icons, "deleted.ico"));

        Assert.Equal(0, Uninstall());

        Assert.Empty(_errors);
        Assert.False(Directory.Exists(Shortcuts));
        Assert.False(Directory.Exists(Icons));
        Assert.False(Directory.Exists(StartMenu));
        // 桌面資料夾不是我們的，空了也留著。
        Assert.True(Directory.Exists(Desktop));
        Assert.Empty(Names(Desktop));
        Assert.Null(RunValue());
        Assert.Equal(0, Uninstall());
        Assert.Empty(_errors);
    });

    private void DownloadUpdate(params string[] others)
    {
        Directory.CreateDirectory(Updates.Folder);
        string[] own =
        [
            "TaskbarPop-Setup-1.1.0.exe", "TaskbarPop-Setup-1.2.0.exe.part", "state.json", "state.json.1234-5.tmp", "install.log",
        ];
        foreach (var name in own.Concat(others))
            File.WriteAllText(Path.Combine(Updates.Folder, name), name);
    }

    [Fact]
    public void Group_icons_from_own_images_are_removed() => Sta.Run(() =>
    {
        Install();
        GroupIcon.WriteCustom(Path.Combine(Icons, "own.ico"), TestImages.Solid(System.Windows.Media.Colors.Red));

        Assert.Equal(0, Uninstall());

        Assert.False(Directory.Exists(Icons));
    });

    [Fact]
    public void Group_icons_from_older_versions_are_removed() => Sta.Run(() =>
    {
        Install();
        var path = Path.Combine(Icons, "dev.ico");
        // 1.2.0 以前的檔案最後面沒有記號。
        File.WriteAllBytes(path, File.ReadAllBytes(path)[..^1]);
        Assert.False(GroupIcon.IsMarked(File.ReadAllBytes(path)));

        Assert.Equal(0, Uninstall());

        Assert.False(Directory.Exists(Icons));
    });

    [Fact]
    public void Downloaded_updates_are_removed_with_their_folder() => Sta.Run(() =>
    {
        DownloadUpdate();

        Assert.Equal(0, Uninstall());

        Assert.Empty(_errors);
        Assert.False(Directory.Exists(Updates.Folder));
    });

    [Fact]
    public void Files_of_the_user_between_the_updates_stay() => Sta.Run(() =>
    {
        string[] mine = ["TaskbarPop-Setup-1.1.0 (1).exe", "TaskbarPop-Setup-mine.exe", "my-state.json", "note.txt"];
        DownloadUpdate(mine);

        Assert.Equal(0, Uninstall());

        Assert.Empty(_errors);
        Assert.Equal(mine, Names(Updates.Folder));
        Assert.All(mine, name => Assert.Equal(name, File.ReadAllText(Path.Combine(Updates.Folder, name))));
    });

    [Fact]
    public void An_update_that_cannot_be_deleted_does_not_keep_the_others() => Sta.Run(() =>
    {
        DownloadUpdate();
        // 依處理的順序，刪不掉的是第一個。
        using (new HeldFile(Updates.Installer("1.1.0"), FileShare.Read))
            Assert.Equal(0, Uninstall());

        Assert.IsType<IOException>(Assert.Single(_errors));
        Assert.Equal(["TaskbarPop-Setup-1.1.0.exe"], Names(Updates.Folder));
    });

    [Fact]
    public void Everything_else_on_the_desktop_stays() => Sta.Run(() =>
    {
        Install();
        // 使用者自己從 shortcuts 複製過去的，也指向這個執行檔。
        ShortcutWriter.Write(Path.Combine(Desktop, "開發.lnk"), "dev", Exe, "");
        File.WriteAllText(Path.Combine(Desktop, "筆記.txt"), "keep");

        Assert.Equal(0, Uninstall());

        Assert.Empty(_errors);
        Assert.Equal(new[] { "筆記.txt", "開發.lnk" }.Order(StringComparer.Ordinal), Names(Desktop));
    });

    [Fact]
    public void Desktop_shortcut_of_another_copy_stays() => Sta.Run(() =>
    {
        Install();
        ShortcutWriter.WriteDesktop(Desktop, OtherExe);

        Assert.Equal(0, Uninstall());

        Assert.Empty(_errors);
        Assert.Equal(OtherExe, ShortcutWriter.Read(Path.Combine(Desktop, "TaskbarPop.lnk")).Target);
    });

    [Fact]
    public void Desktop_file_that_cannot_be_read_as_a_shortcut_stays() => Sta.Run(() =>
    {
        Install();
        var path = Path.Combine(Desktop, "TaskbarPop.lnk");
        File.WriteAllText(path, "mine");

        Assert.Equal(0, Uninstall());

        Assert.Empty(_errors);
        Assert.Equal("mine", File.ReadAllText(path));
    });

    [Fact]
    public void Files_of_the_user_and_of_another_copy_stay() => Sta.Run(() =>
    {
        Install();
        AutoStartOf(OtherExe).TurnOn();
        foreach (var folder in new[] { Shortcuts, StartMenu })
        {
            ShortcutWriter.Write(Path.Combine(folder, "另一份.lnk"), "dev", OtherExe, "");
            ShortcutWriter.Write(Path.Combine(folder, "記事本.lnk"), "dev", Path.Combine(Environment.SystemDirectory, "notepad.exe"), "");
            File.WriteAllText(Path.Combine(folder, "筆記.txt"), "keep");
        }
        var appIcon = Path.Combine(Repository.Root, "src", "TaskbarPop", "TaskbarPop.ico");
        File.Copy(appIcon, Path.Combine(Icons, "chat.ico"));
        File.WriteAllText(Path.Combine(Icons, "short.ico"), "mine");

        Assert.Equal(0, Uninstall());

        Assert.Empty(_errors);
        var kept = new[] { "另一份.lnk", "記事本.lnk", "筆記.txt" }.Order(StringComparer.Ordinal);
        Assert.Equal(kept, Names(Shortcuts));
        Assert.Equal(kept, Names(StartMenu));
        Assert.Equal(["chat.ico", "short.ico"], Names(Icons));
        Assert.Equal(File.ReadAllBytes(appIcon), File.ReadAllBytes(Path.Combine(Icons, "chat.ico")));
        Assert.Equal($"\"{OtherExe}\" --background", RunValue());
    });

    private void AssertNothingRemoved()
    {
        Assert.Equal(new[] { "TaskbarPop 設定.lnk", "開發.lnk" }.Order(StringComparer.Ordinal), Names(Shortcuts));
        Assert.Equal(["開發.lnk"], Names(StartMenu));
        Assert.Equal(["TaskbarPop.lnk"], Names(Desktop));
        Assert.Equal(["dev.ico"], Names(Icons));
        Assert.Equal($"\"{Exe}\" --background", RunValue());
    }

    [Fact]
    public void The_program_exits_before_anything_is_removed() => Sta.Run(() =>
    {
        Install();
        AutoStartOf(Exe).TurnOn();
        var exits = 0;

        Assert.Equal(0, Uninstall(() =>
        {
            exits++;
            AssertNothingRemoved();
            return true;
        }));

        Assert.Equal(1, exits);
        Assert.Empty(_errors);
        Assert.False(Directory.Exists(Shortcuts));
        Assert.Null(RunValue());
    });

    [Fact]
    public void Nothing_is_removed_when_the_program_does_not_exit() => Sta.Run(() =>
    {
        Install();
        AutoStartOf(Exe).TurnOn();

        Assert.Equal(1, Uninstall(() => false));

        AssertNothingRemoved();
        Assert.Equal("TaskbarPop 沒有結束，所以什麼都沒有移除。", Assert.IsType<TimeoutException>(Assert.Single(_errors)).Message);
    });

    [Fact]
    public void Nothing_is_removed_when_the_program_cannot_be_asked_to_exit() => Sta.Run(() =>
    {
        Install();
        AutoStartOf(Exe).TurnOn();
        var problem = new InvalidOperationException("用系統管理員身分在執行");

        Assert.Equal(1, Uninstall(() => throw problem));

        AssertNothingRemoved();
        Assert.Same(problem, Assert.Single(_errors));
    });

    [Fact]
    public void One_failure_does_not_stop_the_rest() => Sta.Run(() =>
    {
        Install();
        AutoStartOf(Exe).TurnOn();
        File.Copy(Path.Combine(Icons, "dev.ico"), Path.Combine(Icons, "later.ico"));
        using (File.Open(Path.Combine(Icons, "dev.ico"), FileMode.Open, FileAccess.Read, FileShare.Read))
            Assert.Equal(0, Uninstall());

        Assert.IsType<IOException>(Assert.Single(_errors));
        Assert.Equal(["dev.ico"], Names(Icons));
        Assert.False(Directory.Exists(Shortcuts));
        Assert.False(Directory.Exists(StartMenu));
        Assert.Null(RunValue());
    });

    [Fact]
    public void A_shortcut_that_cannot_be_deleted_does_not_keep_the_next_one() => Sta.Run(() =>
    {
        Install();
        // 依處理的順序，刪不掉的是第一個。
        var (stuck, next) = Directory.GetFiles(Shortcuts, "*.lnk") is [var first, var second] ? (first, second) : throw new InvalidOperationException();
        using (new HeldFile(stuck, FileShare.Read))
            Assert.Equal(0, Uninstall());

        Assert.IsType<IOException>(Assert.Single(_errors));
        Assert.True(File.Exists(stuck));
        Assert.False(File.Exists(next));
        Assert.False(Directory.Exists(StartMenu));
        Assert.False(Directory.Exists(Icons));

        // 放開之後再清一次，就什麼都不剩。
        Assert.Equal(0, Uninstall());
        Assert.Single(_errors);
        Assert.False(Directory.Exists(Shortcuts));
    });

    [Fact]
    public void Start_menu_and_auto_start_are_left_alone_without_a_place() => Sta.Run(() =>
    {
        Install();
        AutoStartOf(Exe).TurnOn();

        Assert.Equal(0, Uninstaller.Run(() => true, Exe, Shortcuts, Icons, Updates, null, Desktop, null, _errors.Add));

        Assert.Equal(["開發.lnk"], Names(StartMenu));
        Assert.Equal($"\"{Exe}\" --background", RunValue());
        Assert.False(Directory.Exists(Shortcuts));
    });
}
