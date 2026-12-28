using System.Diagnostics;
using System.Text;
using TaskbarPop.Core;

namespace TaskbarPop.Tests;

public sealed class GroupDocumentTests : IDisposable
{
    private const string Mixed = """
        {
          // 手寫的註解
          "Groups": [
            { "ID": "dev", "Name": "開發", "note": "x", "Items": [
              { "name": "終端機", "appId": "wt", "path": "C:\\both.exe" },
              { "path": "%USERPROFILE%\\repos" },
              { "NAME": "第三個", "AppId": "three", "extra": { "b": 1.50, "a": [true, null] } },
            ] },
            { "id": "chat", "items": [ { "appId": "line" } ], "tags": ["家　裡", "𠮷😀"] },
          ],
          "version": 1e2,
        }
        """;

    private const string Simple = """{ "groups": [ { "id": "dev", "name": "開發", "items": [ { "name": "A", "appId": "a" } ] } ] }""";

    private readonly TempFolder _temp = new();
    private readonly FixedClock _clock = new();

    private string FilePath => _temp.File("groups.json");
    private string BackupFolder => _temp.File("backups");

    public void Dispose() => _temp.Dispose();

    private GroupDocument Load() => GroupDocument.Load(FilePath, _clock);

    private GroupDocument Load(string content)
    {
        File.WriteAllText(FilePath, content);
        return Load();
    }

    private string[] BackupNames() => [.. Directory.GetFiles(BackupFolder).Select(p => Path.GetFileName(p)).Order(StringComparer.Ordinal)];

    private static string Items(int count) =>
        string.Join(",", Enumerable.Range(1, count).Select(i => $$"""{ "name": "App{{i}}", "appId": "id{{i}}" }"""));

    [Fact]
    public void Renaming_and_moving_keep_everything_else_as_written()
    {
        var document = Load(Mixed);

        Assert.True(document.RenameGroup("dev", " 工作 "));
        Assert.True(document.MoveItem("dev", 1, 0));
        Assert.Equal(new SaveResult(SaveStatus.Saved), document.Save());

        Assert.Equal("""
            {
              "Groups": [
                {
                  "ID": "dev",
                  "Name": "工作",
                  "note": "x",
                  "Items": [
                    {
                      "path": "%USERPROFILE%\\repos"
                    },
                    {
                      "name": "終端機",
                      "appId": "wt",
                      "path": "C:\\both.exe"
                    },
                    {
                      "NAME": "第三個",
                      "AppId": "three",
                      "extra": {
                        "b": 1.50,
                        "a": [
                          true,
                          null
                        ]
                      }
                    }
                  ]
                },
                {
                  "id": "chat",
                  "items": [
                    {
                      "appId": "line"
                    }
                  ],
                  "tags": [
                    "家　裡",
                    "𠮷😀"
                  ]
                }
              ],
              "version": 1e2
            }

            """.ReplaceLineEndings("\n"), File.ReadAllText(FilePath));
        Assert.Equal((byte)'{', File.ReadAllBytes(FilePath)[0]);
    }

    [Fact]
    public void Groups_show_the_same_names_and_targets_as_the_pop_up()
    {
        var document = Load("""
            { "groups": [ { "id": "empty", "items": [] }, { "id": "dev", "name": "開發", "items": [ { "path": "%SystemRoot%\\x" }, { "appId": "b", "path": "c" } ] } ] }
            """);

        Assert.Equal([("empty", "empty", 0), ("dev", "開發", 2)], document.Groups.Select(g => (g.Id, g.Name, g.Items.Count)));
        Assert.Equal(
            [new PopItem(@"%SystemRoot%\x", null, Environment.GetEnvironmentVariable("SystemRoot") + @"\x"), new PopItem("b", "b", null)],
            document.Groups[1].Items);
    }

    [Fact]
    public void Special_characters_in_names_survive_a_save()
    {
        var document = Load(Simple);
        const string name = "a\"\\u0041\\\t　<&>";

        Assert.True(document.RenameGroup("dev", name));
        Assert.Equal(SaveStatus.Saved, document.Save().Status);

        Assert.Equal(name, Load().Groups.Single().Name);
        Assert.Contains("""
            "name": "a\"\\u0041\\\t　<&>"
            """, File.ReadAllText(FilePath));
    }

    [Fact]
    public void Items_can_be_added_renamed_and_removed()
    {
        var document = Load(Simple);

        Assert.Equal(AddResult.Added, document.AddItem("dev", new PopItem("B", "b", null)));
        Assert.Equal(AddResult.Added, document.AddItem("dev", new PopItem("C", null, @"C:\c.lnk")));
        Assert.Equal(AddResult.NoGroup, document.AddItem("none", new PopItem("B", "b", null)));
        Assert.True(document.RenameItem("dev", 1, " 乙 "));
        Assert.Equal(0, document.RemoveItem("dev", 0)!.Index);
        Assert.Null(document.RemoveItem("dev", 2));
        Assert.False(document.MoveItem("dev", 0, 2));
        Assert.False(document.MoveItem("dev", -1, 0));
        Assert.Equal(SaveStatus.Saved, document.Save().Status);

        Assert.Equal([new PopItem("乙", "b", null), new PopItem("C", null, @"C:\c.lnk")], Load().Groups.Single().Items);
    }

    [Fact]
    public void Administrator_can_be_turned_on_and_off_without_leaving_a_trace()
    {
        var document = Load(Simple);
        document.AddItem("dev", new PopItem("B", "b", null));
        document.Save();
        var before = File.ReadAllText(FilePath);

        Assert.True(document.SetAdmin("dev", 1, true));
        Assert.Equal(SaveStatus.Saved, document.Save().Status);
        Assert.Equal([false, true], Load().Groups.Single().Items.Select(i => i.IsAdmin));

        Assert.True(document.SetAdmin("dev", 1, true));
        Assert.Equal(SaveStatus.Unchanged, document.Save().Status);
        Assert.True(document.SetAdmin("dev", 1, false));
        Assert.Equal(SaveStatus.Saved, document.Save().Status);
        Assert.Equal(before, File.ReadAllText(FilePath));

        Assert.False(document.SetAdmin("dev", 2, true));
        Assert.False(document.SetAdmin("dev", -1, true));
        Assert.False(document.SetAdmin("none", 0, true));
    }

    [Fact]
    public void Same_app_or_path_is_not_added_twice()
    {
        var document = Load("""
            { "groups": [ { "id": "dev", "items": [ { "appId": "Both", "path": "C:\\both.exe" }, { "path": "%SystemRoot%\\x.exe" } ] } ] }
            """);

        Assert.Equal(AddResult.AlreadyThere, document.AddItem("dev", new PopItem("n", "both", null)));
        Assert.Equal(AddResult.AlreadyThere, document.AddItem("dev", new PopItem("n", null, @"c:\BOTH.exe")));
        Assert.Equal(AddResult.AlreadyThere,
            document.AddItem("dev", new PopItem("n", null, Environment.GetEnvironmentVariable("SystemRoot") + @"\x.exe")));
        Assert.Equal(2, document.Groups.Single().Items.Count);
    }

    [Fact]
    public void Group_holds_at_most_twelve_items()
    {
        var document = Load($$"""{ "groups": [ { "id": "g", "items": [ {{Items(12)}} ] } ] }""");

        Assert.Equal(AddResult.Full, document.AddItem("g", new PopItem("new", "new", null)));
        Assert.Equal(AddResult.AlreadyThere, document.AddItem("g", new PopItem("new", "id3", null)));

        var removed = document.RemoveItem("g", 3)!;
        Assert.Equal(AddResult.Added, document.AddItem("g", new PopItem("new", "new", null)));
        Assert.Equal(AddResult.Full, document.RestoreItem(removed));
        Assert.Equal(12, document.Groups.Single().Items.Count);
    }

    [Fact]
    public void Restoring_puts_the_same_content_back_in_the_same_place()
    {
        var document = Load(Mixed);
        Assert.True(document.RenameGroup("chat", "通訊"));
        Assert.Equal(SaveStatus.Saved, document.Save().Status);
        var before = File.ReadAllText(FilePath);

        var item = document.RemoveItem("dev", 1)!;
        var group = document.RemoveGroup("dev")!;
        Assert.Equal(SaveStatus.Saved, document.Save().Status);
        Assert.Equal(["chat"], Load().Groups.Select(g => g.Id));

        // 重新載入之後才復原，也要能放回去。
        document = Load();
        Assert.Equal(AddResult.NoGroup, document.RestoreItem(item));
        Assert.True(document.RestoreGroup(group));
        Assert.False(document.RestoreGroup(group));
        Assert.Equal(AddResult.Added, document.RestoreItem(item));
        Assert.Equal(SaveStatus.Saved, document.Save().Status);

        Assert.Equal(before, File.ReadAllText(FilePath));
    }

    [Theory]
    [InlineData(0, "A", null)]
    [InlineData(1, null, @"c:\WINDOWS\x.exe")]
    public void App_that_was_added_again_is_not_restored(int index, string? appId, string? path)
    {
        var document = Load("""{ "groups": [ { "id": "dev", "items": [ { "appId": "a" }, { "path": "C:\\Windows\\x.exe" } ] } ] }""");
        var removed = document.RemoveItem("dev", index)!;
        Assert.Equal(AddResult.Added, document.AddItem("dev", new PopItem("又加一次", appId, path)));

        Assert.Equal(AddResult.AlreadyThere, document.RestoreItem(removed));

        Assert.Equal(2, document.Groups.Single().Items.Count);
        Assert.Equal("又加一次", document.Groups.Single().Items[1].Name);
    }

    [Fact]
    public void App_that_was_there_twice_from_the_start_can_be_restored()
    {
        var document = Load("""{ "groups": [ { "id": "dev", "items": [ { "name": "一", "appId": "a" }, { "name": "二", "appId": "a" } ] } ] }""");
        var removed = document.RemoveItem("dev", 0)!;

        Assert.Equal(AddResult.Added, document.RestoreItem(removed));

        Assert.Equal(["一", "二"], document.Groups.Single().Items.Select(i => i.Name));
    }

    [Fact]
    public void Blank_or_too_long_names_are_rejected_and_the_old_name_stays()
    {
        var document = Load(Simple);

        Assert.False(document.RenameGroup("dev", " \t　"));
        Assert.False(document.RenameGroup("dev", new string('長', 41)));
        Assert.False(document.RenameItem("dev", 0, ""));
        Assert.Null(document.AddGroup("  "));

        Assert.Equal("開發", document.Groups.Single().Name);
        Assert.Equal("A", document.Groups.Single().Items.Single().Name);
        Assert.Equal(SaveStatus.Unchanged, document.Save().Status);
        Assert.Equal(Simple, File.ReadAllText(FilePath));
        Assert.True(document.RenameGroup("dev", new string('長', 40)));
    }

    [Fact]
    public void Confirming_the_shown_name_does_not_write_a_missing_name()
    {
        var document = Load("""{ "groups": [ { "id": "dev", "items": [ { "appId": "a" }, { "path": "%TEMP%\\x" } ] } ] }""");
        var before = File.ReadAllBytes(FilePath);

        Assert.True(document.RenameGroup("dev", "dev"));
        Assert.True(document.RenameItem("dev", 0, "a"));
        Assert.True(document.RenameItem("dev", 1, @"%TEMP%\x"));

        Assert.Equal(SaveStatus.Unchanged, document.Save().Status);
        Assert.Equal(before, File.ReadAllBytes(FilePath));
        Assert.False(Directory.Exists(BackupFolder));
    }

    [Fact]
    public void New_group_ids_are_valid_and_unique()
    {
        var document = Load();

        var ids = Enumerable.Range(1, 1000).Select(i => document.AddGroup($"群組 {i}")!).ToList();

        Assert.All(ids, id => Assert.Matches(@"^g-[0-9a-f]{8}\z", id));
        Assert.All(ids, id => Assert.Matches(@"^[a-z0-9-]{1,32}\z", id));
        Assert.Equal(1000, ids.Distinct().Count());
        Assert.Equal(ids, document.Groups.Select(g => g.Id));
    }

    [Theory]
    [InlineData("{ \"groups\": [ ", "groups.json 第 1 行第 15 個字附近的格式有誤。")]
    [InlineData("", "groups.json 第 1 行第 1 個字附近的格式有誤。")]
    [InlineData("""{ "groups": [ { "id": "a", "items": [] }, { "id": "a", "items": [] } ] }""", "群組 id「a」重複了，只會使用第一個。")]
    [InlineData("""{ "groups": [ { "id": "a", "items": [ { "appId": "x" }, { "name": "壞的" } ] } ] }""", "群組「a」的「壞的」沒有填 appId 或 path。")]
    [InlineData("""{ "groups": [ { "id": "a", "Name": "x", "name": "y", "items": [] } ] }""", "groups.json 裡的「name」重複了，請先刪掉一個。")]
    [InlineData("""{ "groups": [], "other": [ { "k": 1, "K": 2 } ] }""", "groups.json 裡的「K」重複了，請先刪掉一個。")]
    [InlineData("""{ "groups": [], "note": "\ud800" }""", "groups.json 裡有不完整的 \\u 跳脫字元，請先改掉。")]
    [InlineData("""{ "groups": [], "\ud800": 1 }""", "groups.json 裡有不完整的 \\u 跳脫字元，請先改掉。")]
    public void File_with_errors_is_locked_and_never_written(string content, string error)
    {
        AssertLocked(Encoding.UTF8.GetBytes(content), error);
    }

    [Fact]
    public void Group_with_too_many_items_is_locked() => AssertLocked(
        Encoding.UTF8.GetBytes($$"""{ "groups": [ { "id": "g", "items": [ {{Items(13)}} ] } ] }"""),
        "群組「g」最多放 12 個 App，後面的不會顯示。");

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void File_that_is_not_utf8_is_locked(bool bom)
    {
        // 「開發」的 Big5 編碼。
        byte[] content = [.. bom ? Encoding.UTF8.Preamble : [], .. "{ \"groups\": [], \"note\": \""u8, 0xB6, 0x7D, 0xB5, 0x6F, .. "\" }"u8];
        AssertLocked(content, "groups.json 不是 UTF-8 編碼，請改用 UTF-8 重新存檔。");
    }

    [Theory]
    [InlineData("utf-16")]
    [InlineData("utf-16BE")]
    [InlineData("utf-32")]
    public void Other_unicode_encodings_with_a_bom_are_locked(string name)
    {
        var encoding = Encoding.GetEncoding(name);
        AssertLocked([.. encoding.GetPreamble(), .. encoding.GetBytes(Simple)], "groups.json 不是 UTF-8 編碼，請改用 UTF-8 重新存檔。");
    }

    [Fact]
    public void File_that_cannot_be_read_is_locked_with_a_reason()
    {
        File.WriteAllText(FilePath, Simple);
        using (new FileStream(FilePath, FileMode.Open, FileAccess.Read, FileShare.None))
            Assert.Equal(["讀不到 groups.json：檔案正在被其他程式使用，或沒有寫入權限。"], Load().Errors);
    }

    private void AssertLocked(byte[] content, string error)
    {
        File.WriteAllBytes(FilePath, content);

        var document = Load();

        Assert.Equal([error], document.Errors);
        Assert.Empty(document.Groups);
        Assert.Null(document.AddGroup("新群組"));
        Assert.False(document.RenameGroup("a", "b"));
        Assert.Equal(SaveStatus.Locked, document.Save().Status);
        Assert.Equal(content, File.ReadAllBytes(FilePath));
        Assert.Equal([FilePath], Directory.GetFileSystemEntries(_temp.Path));
    }

    [Fact]
    public void File_changed_elsewhere_is_not_overwritten()
    {
        var document = Load(Simple);
        Assert.True(document.RenameGroup("dev", "我的"));
        // 長度與時間都相同，只有內容不同。
        var written = File.GetLastWriteTimeUtc(FilePath);
        var theirs = Simple.Replace("開發", "別人");
        File.WriteAllText(FilePath, theirs);
        File.SetLastWriteTimeUtc(FilePath, written);

        Assert.Equal(SaveStatus.ChangedElsewhere, document.Save().Status);
        Assert.Equal(theirs, File.ReadAllText(FilePath));
        Assert.Equal("別人", Load().Groups.Single().Name);

        File.Delete(FilePath);
        Assert.Equal(SaveStatus.ChangedElsewhere, document.Save().Status);
        Assert.False(File.Exists(FilePath));
    }

    [Fact]
    public void Each_load_backs_up_once_and_the_original_is_kept_forever()
    {
        var original = Encoding.UTF8.GetPreamble().Concat(Encoding.UTF8.GetBytes(Mixed)).ToArray();
        File.WriteAllBytes(FilePath, original);
        var versions = new List<byte[]>();
        for (var i = 1; i <= 3; i++)
        {
            versions.Add(File.ReadAllBytes(FilePath));
            var document = Load();
            Assert.True(document.RenameGroup("dev", $"第 {i} 次"));
            Assert.Equal(SaveStatus.Saved, document.Save().Status);
            Assert.True(document.RenameGroup("dev", $"第 {i} 次又改"));
            Assert.Equal(SaveStatus.Saved, document.Save().Status);
            _clock.Advance(TimeSpan.FromMinutes(1));
        }

        Assert.Equal(
            ["groups-20260102-030405.json", "groups-20260102-030505.json", "groups-20260102-030605.json", "groups-original.json"],
            BackupNames());
        Assert.Equal(original, File.ReadAllBytes(Path.Combine(BackupFolder, "groups-original.json")));
        Assert.Equal(versions, BackupNames()[..3].Select(n => File.ReadAllBytes(Path.Combine(BackupFolder, n))));
    }

    [Fact]
    public void Version_edited_elsewhere_is_backed_up_after_reloading()
    {
        var document = Load(Simple);
        Assert.True(document.RenameGroup("dev", "一"));
        Assert.Equal(SaveStatus.Saved, document.Save().Status);
        var commented = "// 別處加的註解\n" + File.ReadAllText(FilePath);
        File.WriteAllText(FilePath, commented);
        Assert.True(document.RenameGroup("dev", "二"));
        Assert.Equal(SaveStatus.ChangedElsewhere, document.Save().Status);

        document = Load();
        Assert.True(document.RenameGroup("dev", "二"));
        Assert.Equal(SaveStatus.Saved, document.Save().Status);

        // 時鐘沒有前進，所以是同一秒的第二份。
        Assert.Equal(["groups-20260102-030405-2.json", "groups-20260102-030405.json", "groups-original.json"], BackupNames());
        Assert.Equal(commented, File.ReadAllText(Path.Combine(BackupFolder, "groups-20260102-030405-2.json")));
        Assert.Equal(Simple, File.ReadAllText(Path.Combine(BackupFolder, "groups-20260102-030405.json")));
    }

    [Theory]
    [InlineData(0)]
    [InlineData(60)]
    public void Only_the_ten_latest_dated_backups_are_kept(int secondsBetween)
    {
        Directory.CreateDirectory(BackupFolder);
        File.WriteAllText(Path.Combine(BackupFolder, "groups-mine.json"), "keep");
        File.WriteAllText(FilePath, Simple);
        for (var i = 1; i <= 12; i++)
        {
            var document = Load();
            Assert.True(document.RenameGroup("dev", $"第 {i} 次"));
            Assert.Equal(SaveStatus.Saved, document.Save().Status);
            _clock.Advance(TimeSpan.FromSeconds(secondsBetween));
        }

        var dated = BackupNames().Where(n => n.StartsWith("groups-2", StringComparison.Ordinal)).ToList();
        // 第 i 份備份是第 i 次改動前的內容，所以留下的是第 2 到 11 次改完的樣子。
        Assert.Equal(
            Enumerable.Range(2, 10).Select(i => $"第 {i} 次").Order(StringComparer.Ordinal),
            dated.Select(n => GroupConfigLoader.Load(Path.Combine(BackupFolder, n)).Groups.Single().Name).Order(StringComparer.Ordinal));
        Assert.Equal(Simple, File.ReadAllText(Path.Combine(BackupFolder, "groups-original.json")));
        Assert.Equal("keep", File.ReadAllText(Path.Combine(BackupFolder, "groups-mine.json")));
    }

    [Fact]
    public void Failed_write_leaves_the_file_alone_and_can_be_retried()
    {
        var document = Load(Simple);
        Assert.True(document.RenameGroup("dev", "工作"));

        // 別的程式開著檔案而且不准取代。
        using (new FileStream(FilePath, FileMode.Open, FileAccess.Read, FileShare.Read))
        {
            var result = document.Save();
            Assert.Equal(SaveStatus.Failed, result.Status);
            Assert.Equal("檔案正在被其他程式使用，或沒有寫入權限。", result.Reason);
        }
        Assert.Equal(Simple, File.ReadAllText(FilePath));
        Assert.Equal([FilePath], Directory.GetFiles(_temp.Path));

        Assert.Equal(SaveStatus.Saved, document.Save().Status);
        Assert.Equal("工作", Load().Groups.Single().Name);
    }

    [Theory]
    [InlineData(FileShare.ReadWrite | FileShare.Delete)]
    [InlineData(FileShare.Read)]
    // 連讀都不行。
    [InlineData(FileShare.None)]
    public void File_in_use_for_a_moment_is_still_saved(FileShare share)
    {
        var document = Load(Simple);
        Assert.True(document.RenameGroup("dev", "工作"));
        using var held = new HeldFile(FilePath, share);
        var retries = 0;

        // 第一次沒寫成，才由另一個執行緒在 100ms 後放開。
        var result = document.Save(() =>
        {
            retries++;
            held.ReleaseAfter(TimeSpan.FromMilliseconds(100));
            held.Dispose();
        });

        Assert.Equal(new SaveResult(SaveStatus.Saved), result);
        Assert.Equal(1, retries);
        Assert.Equal("工作", Load().Groups.Single().Name);
        Assert.Equal([FilePath], Directory.GetFiles(_temp.Path));
        Assert.Equal(["groups-20260102-030405.json", "groups-original.json"], BackupNames());
    }

    [Fact]
    public void File_that_stays_in_use_fails_after_about_a_second()
    {
        var document = Load(Simple);
        Assert.True(document.RenameGroup("dev", "工作"));
        var time = Stopwatch.StartNew();
        using (new HeldFile(FilePath))
        {
            var result = document.Save();
            Assert.Equal((SaveStatus.Failed, "檔案正在被其他程式使用，或沒有寫入權限。"), (result.Status, result.Reason));
        }

        // 上限放寬，電腦很忙時才不會誤判。
        Assert.InRange(time.Elapsed.TotalSeconds, 0.9, 10);
        Assert.Equal(Simple, File.ReadAllText(FilePath));
        Assert.Equal([FilePath], Directory.GetFiles(_temp.Path));
        Assert.Equal(["groups-20260102-030405.json", "groups-original.json"], BackupNames());
    }

    [Fact]
    public void File_changed_while_waiting_is_not_overwritten()
    {
        var document = Load(Simple);
        Assert.True(document.RenameGroup("dev", "工作"));
        var theirs = Simple.Replace("開發", "別人");
        using var held = new HeldFile(FilePath);

        var result = document.Save(() =>
        {
            File.WriteAllText(FilePath, theirs);
            held.Dispose();
        });

        Assert.Equal(new SaveResult(SaveStatus.ChangedElsewhere), result);
        Assert.Equal(theirs, File.ReadAllText(FilePath));
        Assert.Equal([FilePath], Directory.GetFiles(_temp.Path));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Backup_in_use_is_tried_again(bool released)
    {
        var document = Load(Simple);
        Assert.True(document.RenameGroup("dev", "工作"));
        Directory.CreateDirectory(BackupFolder);
        var tempFile = SafeFile.TempFor(Path.Combine(BackupFolder, "groups-original.json"));
        File.WriteAllText(tempFile, "");
        SaveResult result;
        using (var held = new HeldFile(tempFile, FileShare.None))
            result = document.Save(released ? held.Dispose : null);

        if (released)
        {
            Assert.Equal(new SaveResult(SaveStatus.Saved), result);
            Assert.Equal(["groups-20260102-030405.json", "groups-original.json"], BackupNames());
            Assert.Equal(Simple, File.ReadAllText(Path.Combine(BackupFolder, "groups-original.json")));
        }
        else
        {
            Assert.Equal(
                (SaveStatus.Failed, "備份失敗，檔案正在被其他程式使用，或沒有寫入權限。"), (result.Status, result.Reason));
            Assert.Equal(Simple, File.ReadAllText(FilePath));
        }
    }

    [Fact]
    public void Failed_backup_stops_the_save()
    {
        File.WriteAllText(BackupFolder, "backups 是檔案，不能當資料夾");
        var document = Load(Simple);
        Assert.True(document.RenameGroup("dev", "工作"));

        var retries = 0;
        var result = document.Save(() => retries++);

        Assert.Equal(SaveStatus.Failed, result.Status);
        Assert.StartsWith("備份失敗，", result.Reason);
        // 等待也沒有用的錯誤不重試。
        Assert.Equal(0, retries);
        Assert.Equal(Simple, File.ReadAllText(FilePath));
    }

    [Fact]
    public void Missing_file_is_created_by_the_first_change()
    {
        var path = _temp.File(@"home\groups.json");
        var document = GroupDocument.Load(path, _clock);
        Assert.Empty(document.Errors);
        Assert.Empty(document.Groups);
        Assert.Equal(SaveStatus.Unchanged, document.Save().Status);
        Assert.False(File.Exists(path));

        var id = document.AddGroup("新群組")!;
        Assert.Equal(SaveStatus.Saved, document.Save().Status);

        Assert.Equal(
            $"{{\n  \"groups\": [\n    {{\n      \"id\": \"{id}\",\n      \"name\": \"新群組\",\n      \"items\": []\n    }}\n  ]\n}}\n",
            File.ReadAllText(path));
        Assert.Equal([path], Directory.GetFileSystemEntries(Path.GetDirectoryName(path)!));
    }

    private sealed class FixedClock : TimeProvider
    {
        private DateTimeOffset _now = new(2026, 1, 2, 3, 4, 5, TimeSpan.Zero);

        public override TimeZoneInfo LocalTimeZone => TimeZoneInfo.Utc;

        public override DateTimeOffset GetUtcNow() => _now;

        public void Advance(TimeSpan time) => _now += time;
    }
}
