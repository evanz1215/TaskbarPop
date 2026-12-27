using TaskbarPop.Core;
using TaskbarPop.Shell;

namespace TaskbarPop.Tests;

public sealed class ShortcutWriterTests : IDisposable
{
    private static readonly string SystemFolder = Environment.SystemDirectory;

    private readonly TempFolder _temp = new();

    private string Shortcuts => _temp.File("shortcuts");
    private string Icons => _temp.File("icons");
    private string Exe => Path.Combine(_temp.Path, "app", "TaskbarPop.exe");

    public ShortcutWriterTests()
    {
        Directory.CreateDirectory(Path.GetDirectoryName(Exe)!);
        File.WriteAllText(Exe, "");
        Directory.CreateDirectory(Shortcuts);
    }

    public void Dispose() => _temp.Dispose();

    private static PopGroup Group(string id, string name) =>
        new(id, name, [new PopItem("檔案總管", "Microsoft.Windows.Explorer", null), new PopItem("記事本", null, Path.Combine(SystemFolder, "notepad.exe"))]);

    private IReadOnlyDictionary<string, string> Rebuild(params PopGroup[] groups) =>
        ShortcutWriter.Rebuild(groups, [], Exe, Shortcuts, Icons);

    private IEnumerable<string?> FileNames() => Directory.GetFiles(Shortcuts).Select(Path.GetFileName).Order(StringComparer.Ordinal);

    [Fact]
    public void Each_group_gets_a_shortcut_with_its_own_arguments_and_app_id() => Sta.Run(() =>
    {
        var written = Rebuild(Group("dev", "開發"), Group("ai-design", "AI/設計"));

        Assert.Equal(Path.Combine(Shortcuts, "開發.lnk"), written["dev"]);
        Assert.Equal(Path.Combine(Shortcuts, "AI_設計.lnk"), written["ai-design"]);
        Assert.Equal(
            new ShortcutInfo(Exe, "--group dev", Path.GetDirectoryName(Exe)!, Path.Combine(Icons, "dev.ico"), 0, "TaskbarPop.Group.dev"),
            ShortcutWriter.Read(written["dev"]));
        Assert.Equal(
            new ShortcutInfo(Exe, "--group ai-design", Path.GetDirectoryName(Exe)!, Path.Combine(Icons, "ai-design.ico"), 0, "TaskbarPop.Group.ai-design"),
            ShortcutWriter.Read(written["ai-design"]));
        Assert.Equal([0, 0, 1, 0, 8, 0], File.ReadAllBytes(Path.Combine(Icons, "dev.ico"))[..6]);
    });

    [Fact]
    public void Rebuild_removes_only_own_shortcuts_of_missing_groups() => Sta.Run(() =>
    {
        Rebuild(Group("dev", "開發"), Group("chat", "通訊"));
        ShortcutWriter.Write(Path.Combine(Shortcuts, "別的程式.lnk"), "chat", Path.Combine(SystemFolder, "notepad.exe"), "");
        File.WriteAllText(Path.Combine(Shortcuts, "壞掉.lnk"), "not a shortcut");
        File.WriteAllText(Path.Combine(Shortcuts, "筆記.txt"), "keep");

        Rebuild(Group("dev", "開發"));

        Assert.Equal(new[] { "別的程式.lnk", "壞掉.lnk", "筆記.txt", "開發.lnk" }.Order(StringComparer.Ordinal), FileNames());
    });

    [Fact]
    public void Rebuild_overwrites_own_shortcut_but_not_a_foreign_one_with_the_same_name() => Sta.Run(() =>
    {
        var notepad = Path.Combine(SystemFolder, "notepad.exe");
        ShortcutWriter.Write(Path.Combine(Shortcuts, "開發.lnk"), "dev", notepad, "");
        ShortcutWriter.Write(Path.Combine(Shortcuts, "通訊.lnk"), "chat", @"C:\old\TaskbarPop.exe", "");

        var written = Rebuild(Group("dev", "開發"), Group("chat", "通訊"));

        Assert.Equal(notepad, ShortcutWriter.Read(Path.Combine(Shortcuts, "開發.lnk")).Target, ignoreCase: true);
        Assert.Equal(Path.Combine(Shortcuts, "開發 (dev).lnk"), written["dev"]);
        Assert.Equal("--group dev", ShortcutWriter.Read(written["dev"]).Arguments);
        Assert.Equal(Path.Combine(Shortcuts, "通訊.lnk"), written["chat"]);
        Assert.Equal(Exe, ShortcutWriter.Read(written["chat"]).Target);
    });

    [Fact]
    public void Renaming_a_group_removes_the_shortcut_with_the_old_name() => Sta.Run(() =>
    {
        Rebuild(Group("dev", "開發"), Group("chat", "通訊"));

        var written = Rebuild(Group("dev", "寫程式"), Group("chat", "通訊"));

        Assert.Equal(Path.Combine(Shortcuts, "寫程式.lnk"), written["dev"]);
        Assert.Equal(new[] { "寫程式.lnk", "通訊.lnk" }.Order(StringComparer.Ordinal), FileNames());
    });

    [Fact]
    public void Emptied_group_keeps_its_shortcut_and_a_new_empty_group_has_none() => Sta.Run(() =>
    {
        Rebuild(Group("dev", "開發"), Group("chat", "通訊"));
        PopGroup emptied = new("dev", "改過名", []);
        PopGroup fresh = new("g-1", "新群組", []);

        ShortcutWriter.Rebuild([Group("chat", "通訊")], [emptied, fresh], Exe, Shortcuts, Icons);
        Assert.Equal(new[] { "通訊.lnk", "開發.lnk" }.Order(StringComparer.Ordinal), FileNames());
        Assert.Equal("--group dev", ShortcutWriter.Read(Path.Combine(Shortcuts, "開發.lnk")).Arguments);

        ShortcutWriter.Rebuild([Group("chat", "通訊"), Group("g-1", "新群組")], [emptied], Exe, Shortcuts, Icons);
        Assert.Equal(new[] { "新群組.lnk", "通訊.lnk", "開發.lnk" }.Order(StringComparer.Ordinal), FileNames());
        Assert.Equal("--group g-1", ShortcutWriter.Read(Path.Combine(Shortcuts, "新群組.lnk")).Arguments);
    });

    [Fact]
    public void Shortcut_of_an_emptied_group_is_not_taken_over_by_another_group_with_that_name() => Sta.Run(() =>
    {
        Rebuild(Group("dev", "開發"));

        var written = ShortcutWriter.Rebuild([Group("g-1", "開發")], [new PopGroup("dev", "開發", [])], Exe, Shortcuts, Icons);

        Assert.Equal(Path.Combine(Shortcuts, "開發 (g-1).lnk"), written["g-1"]);
        Assert.Equal("--group dev", ShortcutWriter.Read(Path.Combine(Shortcuts, "開發.lnk")).Arguments);
    });

    [Fact]
    public void Shortcut_is_found_by_group_whatever_its_file_name() => Sta.Run(() =>
    {
        Assert.False(ShortcutWriter.Exists(_temp.File("沒有這個資料夾"), "dev"));
        Rebuild(Group("dev", "開發"));
        File.Move(Path.Combine(Shortcuts, "開發.lnk"), Path.Combine(Shortcuts, "改過檔名.lnk"));

        Assert.True(ShortcutWriter.Exists(Shortcuts, "dev"));
        Assert.False(ShortcutWriter.Exists(Shortcuts, "chat"));
    });

    [Fact]
    public void Settings_shortcut_survives_rebuilding_the_groups() => Sta.Run(() =>
    {
        var path = ShortcutWriter.WriteSettings(Shortcuts, Exe);
        Assert.Equal(Path.Combine(Shortcuts, "TaskbarPop 設定.lnk"), path);
        var expected = new ShortcutInfo(Exe, "--settings", Path.GetDirectoryName(Exe)!, "", 0, "TaskbarPop.Settings");
        Assert.Equal(expected, ShortcutWriter.Read(path));

        Rebuild(Group("dev", "開發"));
        Rebuild();
        ShortcutWriter.WriteSettings(Shortcuts, Exe);

        Assert.Equal(["TaskbarPop 設定.lnk"], FileNames());
        Assert.Equal(expected, ShortcutWriter.Read(path));
    });

    [Fact]
    public void Group_named_like_the_settings_shortcut_gets_its_id_in_the_file_name() => Sta.Run(() =>
    {
        // 舊版產生的群組捷徑可能已經用了這個名稱。
        ShortcutWriter.Write(Path.Combine(Shortcuts, "TaskbarPop 設定.lnk"), "dev", Exe, "");

        var written = Rebuild(Group("dev", "taskbarpop 設定"));
        var settings = ShortcutWriter.WriteSettings(Shortcuts, Exe);
        written = Rebuild(Group("dev", "taskbarpop 設定"));

        Assert.Equal(Path.Combine(Shortcuts, "taskbarpop 設定 (dev).lnk"), written["dev"]);
        Assert.Equal("--group dev", ShortcutWriter.Read(written["dev"]).Arguments);
        Assert.Equal("--settings", ShortcutWriter.Read(settings).Arguments);
        Assert.Equal(2, FileNames().Count());
    });

    [Fact]
    public void Settings_shortcut_does_not_overwrite_a_foreign_file() => Sta.Run(() =>
    {
        var path = Path.Combine(Shortcuts, "TaskbarPop 設定.lnk");
        File.WriteAllText(path, "mine");

        Assert.Throws<IOException>(() => ShortcutWriter.WriteSettings(Shortcuts, Exe));

        Assert.Equal("mine", File.ReadAllText(path));
    });

    [Fact]
    public void Nothing_is_removed_when_the_configuration_has_errors() => Sta.Run(() =>
    {
        Rebuild(Group("dev", "開發"), Group("chat", "通訊"));

        ShortcutWriter.Rebuild([Group("dev", "寫程式")], [], Exe, Shortcuts, Icons, removeOld: false);

        Assert.Equal(new[] { "寫程式.lnk", "通訊.lnk", "開發.lnk" }.Order(StringComparer.Ordinal), FileNames());
    });

    /* ---------- 開始功能表 ---------- */

    private string StartMenu => _temp.File("start");

    private string[] StartMenuNames() => [.. Directory.GetFiles(StartMenu).Select(p => Path.GetFileName(p)).Order(StringComparer.Ordinal)];

    private void UpdateStartMenu(PopGroup[] groups, PopGroup[] emptyGroups, string[] add, bool removeOld = true) =>
        ShortcutWriter.UpdateStartMenu(
            StartMenu, ShortcutWriter.Rebuild(groups, emptyGroups, Exe, Shortcuts, Icons, removeOld), emptyGroups, Exe, Icons, add, removeOld);

    [Fact]
    public void Only_groups_that_were_added_are_in_the_start_menu() => Sta.Run(() =>
    {
        PopGroup[] groups = [Group("dev", "開發"), Group("chat", "通訊")];
        UpdateStartMenu(groups, [], []);
        Assert.False(Directory.Exists(StartMenu));

        UpdateStartMenu(groups, [], ["dev", "gone"]);
        UpdateStartMenu(groups, [], []);

        Assert.Equal(["開發.lnk"], StartMenuNames());
        Assert.Equal(ShortcutWriter.Read(Path.Combine(Shortcuts, "開發.lnk")), ShortcutWriter.Read(Path.Combine(StartMenu, "開發.lnk")));
    });

    [Fact]
    public void Start_menu_follows_renamed_emptied_and_deleted_groups() => Sta.Run(() =>
    {
        UpdateStartMenu([Group("dev", "開發"), Group("chat", "通訊")], [], ["dev", "chat"]);

        UpdateStartMenu([Group("dev", "寫程式")], [new PopGroup("chat", "聊天", [])], []);
        Assert.Equal(new[] { "寫程式.lnk", "通訊.lnk" }.Order(StringComparer.Ordinal), StartMenuNames());

        UpdateStartMenu([Group("dev", "寫程式")], [], []);
        Assert.Equal(["寫程式.lnk"], StartMenuNames());

        UpdateStartMenu([], [], []);
        Assert.False(Directory.Exists(StartMenu));
    });

    [Fact]
    public void Foreign_files_in_the_start_menu_are_neither_overwritten_nor_removed() => Sta.Run(() =>
    {
        Directory.CreateDirectory(StartMenu);
        var notepad = Path.Combine(SystemFolder, "notepad.exe");
        ShortcutWriter.Write(Path.Combine(StartMenu, "開發.lnk"), "dev", notepad, "");
        File.WriteAllText(Path.Combine(StartMenu, "筆記.txt"), "keep");
        var before = File.ReadAllBytes(Path.Combine(StartMenu, "開發.lnk"));

        UpdateStartMenu([Group("dev", "開發")], [], ["dev"]);
        Assert.Equal(new[] { "開發 (dev).lnk", "開發.lnk", "筆記.txt" }.Order(StringComparer.Ordinal), StartMenuNames());
        Assert.Equal("--group dev", ShortcutWriter.Read(Path.Combine(StartMenu, "開發 (dev).lnk")).Arguments);

        ShortcutWriter.RemoveFromStartMenu(StartMenu, "dev");

        Assert.Equal(new[] { "開發.lnk", "筆記.txt" }.Order(StringComparer.Ordinal), StartMenuNames());
        Assert.Equal(before, File.ReadAllBytes(Path.Combine(StartMenu, "開發.lnk")));
        Assert.Equal("keep", File.ReadAllText(Path.Combine(StartMenu, "筆記.txt")));
    });

    [Fact]
    public void Start_menu_loses_nothing_when_the_configuration_has_errors() => Sta.Run(() =>
    {
        UpdateStartMenu([Group("dev", "開發"), Group("chat", "通訊")], [], ["dev", "chat"]);

        // 通訊那一組因為寫錯而讀不到，開發剛好改成它的名稱。
        UpdateStartMenu([Group("dev", "通訊")], [], [], removeOld: false);

        Assert.Equal(new[] { "通訊 (dev).lnk", "通訊.lnk", "開發.lnk" }.Order(StringComparer.Ordinal), StartMenuNames());
        Assert.Equal("--group chat", ShortcutWriter.Read(Path.Combine(StartMenu, "通訊.lnk")).Arguments);
    });
}
