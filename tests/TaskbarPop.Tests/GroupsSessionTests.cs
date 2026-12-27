using TaskbarPop.Core;
using TaskbarPop.Settings;
using TaskbarPop.Shell;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

// 存檔失敗會寫 error.log。
[Collection(AppPaths.HomeVariable)]
public sealed class GroupsSessionTests : IDisposable
{
    private const string TwoGroups = """
        {
          "groups": [
            {
              "id": "dev",
              "name": "開發",
              "note": "留著",
              "items": [
                { "name": "檔案總管", "appId": "Microsoft.Windows.Explorer", "extra": 1 },
                { "path": "%WINDIR%\\notepad.exe" }
              ]
            },
            { "id": "chat", "name": "通訊", "items": [ { "name": "記事本", "path": "C:\\Windows\\notepad.exe" } ] }
          ]
        }
        """;

    private const string InUse = "檔案正在被其他程式使用，或沒有寫入權限。";

    private readonly TempFolder _temp = new();
    private readonly TestHome _home;
    private readonly SettingsFiles _files;
    private readonly List<Notice> _notices = [];
    private PinState _pin = PinState.Unknown;

    public GroupsSessionTests()
    {
        _home = new TestHome(_temp);
        _files = new SettingsFiles(
            _temp.File("groups.json"), _temp.File("settings.json"), _temp.File("shortcuts"), _temp.File("icons"), _temp.File("TaskbarPop.exe"));
        File.WriteAllText(_files.Exe, "");
    }

    public void Dispose()
    {
        _home.Dispose();
        _temp.Dispose();
    }

    // 每次存檔都會排好重建才回來，所以存檔後呼叫就會等到那一次做完。
    private static void Rebuilt(GroupsSession session) => Assert.True(session.WaitForShortcuts(TimeSpan.FromSeconds(60)), "捷徑沒有做完");

    private void Run(string? content, Action<GroupsSession> test) => Ui.Run(() =>
    {
        if (content is not null)
            File.WriteAllText(_files.Groups, content);
        var session = new GroupsSession(_files, _ => Task.FromResult(_pin));
        session.Noticed += _notices.Add;
        session.Open();
        try { test(session); }
        finally
        {
            Rebuilt(session);
            session.Close();
        }
    });

    private GroupConfig OnDisk() => GroupConfigLoader.Load(_files.Groups);

    private string[] Shortcuts() => Directory.Exists(_files.Shortcuts)
        ? [.. Directory.GetFiles(_files.Shortcuts).Select(p => Path.GetFileName(p)).Order(StringComparer.Ordinal)]
        : [];

    private string LastNotice => _notices[^1].Text;

    [Fact]
    public void New_group_gets_a_shortcut_with_its_first_app() => Run(null, session =>
    {
        Assert.Null(session.SelectedId);
        Assert.False(File.Exists(_files.Groups));

        session.AddGroup();
        Assert.True(session.SaveNow());
        Rebuilt(session);
        Assert.Equal(["新群組"], OnDisk().EmptyGroups.Select(g => g.Name));
        Assert.Empty(OnDisk().Errors);
        Assert.Empty(Shortcuts());

        session.AddApps([new PopItem("檔案總管", "Microsoft.Windows.Explorer", null)]);
        Assert.True(session.SaveNow());
        Rebuilt(session);
        Assert.Equal(["新群組.lnk"], Shortcuts());
        Assert.Equal($"--group {session.SelectedId}", ShortcutWriter.Read(Path.Combine(_files.Shortcuts, "新群組.lnk")).Arguments);
    });

    [Fact]
    public void New_groups_are_numbered_and_selected() => Run(TwoGroups, session =>
    {
        session.AddGroup();
        session.AddGroup();
        session.AddGroup();

        Assert.Equal(["開發", "通訊", "新群組", "新群組 2", "新群組 3"], session.Groups.Select(g => g.Name));
        Assert.Equal("新群組 3", session.Selected!.Name);
    });

    [Fact]
    public void Typing_is_saved_once_after_a_pause_and_the_shortcut_follows() => Run(TwoGroups, session =>
    {
        session.RenameGroup("工");
        session.RenameGroup("工作");
        Assert.Equal(TwoGroups, File.ReadAllText(_files.Groups));

        Ui.Until(() => OnDisk().Groups[0].Name == "工作", "自動存檔");
        Rebuilt(session);
        Assert.Equal(new[] { "工作.lnk", "通訊.lnk" }.Order(StringComparer.Ordinal), Shortcuts());
    });

    [Fact]
    public void Deleting_a_group_that_was_emptied_removes_its_shortcut() => Run(TwoGroups, session =>
    {
        session.RenameGroup("工作");
        session.SaveNow();
        session.RemoveItem(1);
        session.RemoveItem(0);
        session.SaveNow();
        Rebuilt(session);
        Assert.Equal(new[] { "工作.lnk", "通訊.lnk" }.Order(StringComparer.Ordinal), Shortcuts());

        session.RemoveGroup();
        session.SaveNow();
        Rebuilt(session);
        Assert.Equal(["通訊.lnk"], Shortcuts());
    });

    [Fact]
    public void Deleting_a_group_emptied_before_opening_removes_its_shortcut()
    {
        WriteShortcut("old", "以前的");
        Run("""{ "groups": [ { "id": "old", "name": "以前的", "items": [] } ] }""", session =>
        {
            Assert.Equal(["以前的.lnk"], Shortcuts());

            session.RemoveGroup();
            session.SaveNow();
            Rebuilt(session);

            Assert.Empty(Shortcuts());
        });
    }

    private void WriteShortcut(string id, string name) => Sta.Run(() =>
    {
        Directory.CreateDirectory(_files.Shortcuts);
        ShortcutWriter.Write(Path.Combine(_files.Shortcuts, $"{name}.lnk"), id, _files.Exe, "");
    });

    [Fact]
    public void Renaming_an_empty_group_does_not_rebuild_the_shortcuts() => Run(TwoGroups, session =>
    {
        session.RenameGroup("工作");
        session.AddGroup();
        session.SaveNow();
        Rebuilt(session);
        Directory.Delete(_files.Shortcuts, recursive: true);

        session.RenameGroup("還是空的");
        session.SaveNow();
        Rebuilt(session);

        Assert.Equal(["還是空的"], OnDisk().EmptyGroups.Select(g => g.Name));
        Assert.Empty(Shortcuts());
    });

    [Fact]
    public void Only_names_and_the_first_four_apps_rebuild_the_shortcuts() => Run(TwoGroups, session =>
    {
        session.AddFiles([.. Enumerable.Range(1, 3).Select(i => $@"D:\x\{i}.exe")]);
        session.SaveNow();
        Rebuilt(session);
        Assert.Equal(2, Shortcuts().Length);
        Directory.Delete(_files.Shortcuts, recursive: true);

        // 第五個 App 的名稱與位置都不影響群組圖示。
        session.RenameItem(4, "改名");
        session.AddFiles([@"D:\x\6.exe"]);
        Assert.True(session.MoveItem(5, 4));
        session.SaveNow();
        Rebuilt(session);
        Assert.Equal(["6", "改名"], OnDisk().Groups[0].Items.Skip(4).Select(i => i.Name));
        Assert.Empty(Shortcuts());

        Assert.True(session.MoveItem(5, 0));
        session.SaveNow();
        Rebuilt(session);
        Assert.Equal(2, Shortcuts().Length);
    });

    [Fact]
    public void Removed_app_can_be_restored_in_place() => Run(TwoGroups, session =>
    {
        session.RenameItem(1, "筆記");
        session.SaveNow();
        var before = File.ReadAllText(_files.Groups);

        session.RemoveItem(0);
        session.SaveNow();
        Assert.Equal(["筆記"], OnDisk().Groups[0].Items.Select(i => i.Name));
        Assert.Equal("已移除「檔案總管」。", LastNotice);

        _notices[^1].Undo!();
        session.SaveNow();
        Assert.Equal(before, File.ReadAllText(_files.Groups));
    });

    [Theory]
    [InlineData(false, "已刪除「開發」。")]
    [InlineData(true, "已刪除「開發」。工作列上的圖示要自己取消釘選。")]
    public void Removed_group_can_be_restored_in_place(bool pinned, string text)
    {
        _pin = pinned ? PinState.Pinned : PinState.Unknown;
        Run(TwoGroups, session =>
        {
            session.RenameGroup("開發 ");
            session.RenameItem(1, "筆記");
            session.SaveNow();
            var before = File.ReadAllText(_files.Groups);
            Ui.Until(() => session.Pin == _pin, "查釘選狀態");

            session.RemoveGroup();
            session.SaveNow();
            Assert.Equal(["chat"], OnDisk().Groups.Select(g => g.Id));
            Assert.Equal("chat", session.SelectedId);
            Assert.Equal(text, LastNotice);

            _notices[^1].Undo!();
            session.SaveNow();
            Assert.Equal(before, File.ReadAllText(_files.Groups));
            Assert.Equal("dev", session.SelectedId);
        });
    }

    [Fact]
    public void Restoring_into_a_full_group_says_so() => Run(TwoGroups, session =>
    {
        session.RemoveItem(0);
        var undo = _notices[^1].Undo!;
        session.AddFiles([.. Enumerable.Range(1, 11).Select(i => $@"D:\x\{i}.exe")]);
        Assert.Equal(12, session.Selected!.Items.Count);

        undo();

        Assert.Equal(12, session.Selected!.Items.Count);
        Assert.Equal("一個群組最多 12 個，有 1 個沒加入。", LastNotice);
    });

    [Fact]
    public void Restoring_an_app_that_was_added_again_says_so() => Run(TwoGroups, session =>
    {
        session.RemoveItem(0);
        var undo = _notices[^1].Undo!;
        session.AddApps([new PopItem("又加一次", "microsoft.windows.explorer", null)]);

        undo();

        Assert.Equal(["%WINDIR%\\notepad.exe", "又加一次"], session.Selected!.Items.Select(i => i.Name));
        Assert.Equal("這些已經在群組裡了。", LastNotice);
    });

    [Fact]
    public void Files_go_to_the_given_group_even_when_another_is_selected() => Run(TwoGroups, session =>
    {
        var dev = session.Selected!;
        session.Select("chat");

        session.AddFiles(dev, [@"D:\x\新的.exe"]);

        Assert.Equal([3, 1], session.Groups.Select(g => g.Items.Count));
        Assert.Equal("chat", session.SelectedId);
        Assert.Empty(_notices);
    });

    [Fact]
    public void Files_for_a_group_that_is_gone_are_not_added() => Run(TwoGroups, session =>
    {
        var dev = session.Selected!;
        session.RemoveGroup();

        session.AddFiles(dev, [@"D:\x\新的.exe"]);

        Assert.Equal([("chat", 1)], session.Groups.Select(g => (g.Id, g.Items.Count)));
        Assert.Equal("找不到「開發」，檔案沒有加入。", LastNotice);
    });

    [Fact]
    public void Change_made_elsewhere_wins_over_an_unsaved_one() => Run(TwoGroups, session =>
    {
        session.RenameGroup("沒存到");
        File.WriteAllText(_files.Groups, TwoGroups.Replace("開發", "別處改的"));

        Assert.False(session.SaveNow());

        Assert.Equal("別處改的", session.Selected!.Name);
        Assert.Equal("別處改的", OnDisk().Groups[0].Name);
        Assert.Equal("設定檔在別處改過，已重新載入，剛才的改動沒有存。", LastNotice);
        // 重新載入後可以接著改。
        session.RenameGroup("再改一次");
        Assert.True(session.SaveNow());
        Assert.Equal("再改一次", OnDisk().Groups[0].Name);
    });

    [Fact]
    public void Change_made_elsewhere_shows_up_by_itself() => Run(TwoGroups, session =>
    {
        session.Select("chat");
        File.WriteAllText(_files.Groups, TwoGroups.Replace("通訊", "聊天"));

        Ui.Until(() => session.Selected!.Name == "聊天", "看到別處的改動");

        Assert.Equal("chat", session.SelectedId);
        Assert.Empty(_notices);
    });

    [Fact]
    public void Own_save_is_not_a_change_made_elsewhere() => Run(TwoGroups, session =>
    {
        session.RenameGroup("工作");
        Assert.True(session.SaveNow());
        var redraws = 0;
        session.Changed += () => redraws++;

        // 看到檔案有動靜時呼叫的就是這個。
        session.CheckFile();

        Assert.Equal(0, redraws);
        Assert.Empty(_notices);
    });

    [Fact]
    public void Typing_after_a_save_is_kept_when_the_saved_file_cannot_be_read_for_a_moment() => Run(TwoGroups, session =>
    {
        // 暫存檔改名後就是設定檔，所以存檔一完成，設定檔就已經被占用而讀不到。
        var tempFile = SafeFile.TempFor(_files.Groups);
        File.WriteAllText(tempFile, "");
        using (new HeldFile(tempFile, FileShare.Write | FileShare.Delete))
        {
            session.RenameGroup("工作");
            Assert.True(session.SaveNow());
            Assert.Equal(InUse, SafeFile.Reason(Record.Exception(() => SafeFile.ReadOrNull(_files.Groups))!));
            session.RenameGroup("工作與學習");
        }
        Assert.Equal("工作", OnDisk().Groups[0].Name);

        session.CheckFile();

        Assert.Equal("工作與學習", session.Selected!.Name);
        Assert.Empty(_notices);
        Assert.True(session.SaveNow());
        Assert.Equal("工作與學習", OnDisk().Groups[0].Name);
        Assert.Empty(_notices);
    });

    [Fact]
    public void Change_made_elsewhere_after_a_save_wins_over_typing() => Run(TwoGroups, session =>
    {
        session.RenameGroup("工作");
        Assert.True(session.SaveNow());
        session.RenameGroup("沒存到");
        File.WriteAllText(_files.Groups, TwoGroups.Replace("開發", "別處改的"));

        session.CheckFile();

        Assert.Equal("別處改的", session.Selected!.Name);
        Assert.Equal(["設定檔在別處改過，已重新載入，剛才的改動沒有存。"], _notices.Select(n => n.Text));
        Assert.Equal("別處改的", OnDisk().Groups[0].Name);
    });

    [Theory]
    [InlineData(new byte[] { (byte)'{' }, "groups.json 第 1 行第 2 個字附近的格式有誤。")]
    [InlineData(new byte[] { 0xB6, 0x7D }, "groups.json 不是 UTF-8 編碼，請改用 UTF-8 重新存檔。")]
    public void File_with_errors_is_loaded_only_once(byte[] content, string error) => Run(TwoGroups, session =>
    {
        File.WriteAllBytes(_files.Groups, content);
        session.CheckFile();
        Assert.Equal([error], session.Errors);
        var redraws = 0;
        session.Changed += () => redraws++;

        session.CheckFile();

        Assert.Equal(0, redraws);
    });

    [Fact]
    public void File_with_errors_locks_the_groups_until_it_is_fixed() =>Run(TwoGroups, session =>
    {
        session.Select("chat");
        File.WriteAllText(_files.Groups, "{");
        Ui.Until(() => session.Errors.Count > 0, "看到錯誤");
        Assert.Equal(["groups.json 第 1 行第 2 個字附近的格式有誤。"], session.Errors);
        Assert.Empty(session.Groups);
        session.AddGroup();
        Assert.True(session.SaveNow());
        Assert.Equal("{", File.ReadAllText(_files.Groups));

        File.WriteAllText(_files.Groups, TwoGroups);
        Ui.Until(() => session.Errors.Count == 0, "修好後恢復");
        Assert.Equal("chat", session.SelectedId);
    });

    [Fact]
    public void Change_is_kept_when_the_file_is_in_use_for_a_moment() => Run(TwoGroups, session =>
    {
        session.RenameGroup("工作");
        using var held = new HeldFile(_files.Groups);
        held.ReleaseAfter(TimeSpan.FromMilliseconds(100));

        Assert.True(session.SaveNow());

        Assert.Equal("工作", session.Selected!.Name);
        Assert.Equal("工作", OnDisk().Groups[0].Name);
        Assert.Empty(_notices);
    });

    [Fact]
    public void File_that_stays_in_use_is_explained() => Run(TwoGroups, session =>
    {
        session.RenameGroup("工作");
        using (new HeldFile(_files.Groups))
            Assert.False(session.SaveNow());

        Assert.Equal($"沒有存下來：{InUse}", LastNotice);
        Assert.Equal("開發", session.Selected!.Name);
        Assert.Equal(TwoGroups, File.ReadAllText(_files.Groups));
    });

    [Fact]
    public void Failed_save_goes_back_to_the_file() => Run(TwoGroups, session =>
    {
        File.SetAttributes(_files.Groups, FileAttributes.ReadOnly);
        try
        {
            session.RenameGroup("工作");
            Assert.False(session.SaveNow());
        }
        finally
        {
            File.SetAttributes(_files.Groups, FileAttributes.Normal);
        }

        Assert.Equal($"沒有存下來：{InUse}", LastNotice);
        Assert.Contains("System.UnauthorizedAccessException", TestHome.ErrorLog);
        Assert.Equal("開發", session.Selected!.Name);
        Assert.Equal(TwoGroups, File.ReadAllText(_files.Groups));
    });

    [Fact]
    public void Shortcuts_that_cannot_be_updated_are_explained_and_logged() => Run(TwoGroups, session =>
    {
        Directory.CreateDirectory(_files.Icons);
        using (new FileStream(Path.Combine(_files.Icons, "dev.ico"), FileMode.Create, FileAccess.ReadWrite, FileShare.None))
        {
            session.RenameGroup("工作");
            Assert.True(session.SaveNow());
            Rebuilt(session);
        }
        Ui.Until(() => _notices.Count > 0, "捷徑更新失敗的提示");

        Assert.Equal($"捷徑沒有更新：{InUse}", LastNotice);
        Assert.Contains("System.UnauthorizedAccessException", TestHome.ErrorLog);
    });

    [Fact]
    public void Pinning_is_suggested_only_with_a_shortcut_and_when_surely_not_pinned()
    {
        _pin = PinState.NotPinned;
        Run(TwoGroups, session =>
        {
            Ui.Until(() => session.Pin == PinState.NotPinned, "查釘選狀態");
            Assert.False(session.CanPin);

            session.RenameGroup("工作");
            session.SaveNow();
            Ui.Until(() => session.CanPin, "捷徑做好");
            session.GroupRenamed();
            Assert.Empty(_notices);

            _pin = PinState.Unknown;
            session.CheckPin();
            Ui.Until(() => !session.CanPin, "不知道就不提示");

            _pin = PinState.Pinned;
            session.CheckPin();
            Ui.Until(() => session.Pin == PinState.Pinned, "查到已釘選");
            Assert.False(session.CanPin);
            session.GroupRenamed();
            Assert.Equal("工作列上的名稱要重新釘選才會更新。", LastNotice);
        });
    }
}
