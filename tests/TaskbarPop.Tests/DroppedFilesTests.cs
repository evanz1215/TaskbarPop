using TaskbarPop.Core;
using TaskbarPop.Settings;

namespace TaskbarPop.Tests;

public sealed class DroppedFilesTests : IDisposable
{
    private readonly TempFolder _temp = new();
    private readonly GroupDocument _document;
    private readonly string _group;

    public DroppedFilesTests()
    {
        _document = GroupDocument.Load(_temp.File("groups.json"));
        _group = _document.AddGroup("新群組")!;
    }

    public void Dispose() => _temp.Dispose();

    private IReadOnlyList<PopItem> Items => _document.Groups[0].Items;

    private static string[] Paths(int from, int count) => [.. Enumerable.Range(from, count).Select(i => $@"D:\x\{i}.exe")];

    [Fact]
    public void File_keeps_its_path_and_is_named_after_the_file()
    {
        Assert.Null(DroppedFiles.Add(_document, _group, [@"D:\x\MyApp.exe"]));

        Assert.Equal([new PopItem("MyApp", null, @"D:\x\MyApp.exe")], Items);
    }

    [Fact]
    public void Folders_and_files_without_a_name_part_are_named_in_full()
    {
        var folder = Directory.CreateDirectory(_temp.File("my.project")).FullName;

        Assert.Equal("my.project", DroppedFiles.ToItem(folder).Name);
        Assert.Equal(".gitignore", DroppedFiles.ToItem(@"D:\x\.gitignore").Name);
        Assert.Equal(@"D:\", DroppedFiles.ToItem(@"D:\").Name);
    }

    [Fact]
    public void Only_twelve_fit_and_the_rest_is_reported()
    {
        Assert.Null(DroppedFiles.Add(_document, _group, Paths(1, 10)));

        // 兩個已經在群組裡的不算沒加入。
        var message = DroppedFiles.Add(_document, _group, Paths(9, 7));

        Assert.Equal("一個群組最多 12 個，有 3 個沒加入。", message);
        Assert.Equal(Paths(1, 12), Items.Select(i => i.Path));
    }

    [Fact]
    public void Dropping_only_known_files_says_so()
    {
        DroppedFiles.Add(_document, _group, Paths(1, 2));

        Assert.Equal("這些已經在群組裡了。", DroppedFiles.Add(_document, _group, Paths(1, 2)));
        Assert.Null(DroppedFiles.Add(_document, _group, Paths(2, 2)));
        Assert.Equal(Paths(1, 3), Items.Select(i => i.Path));
    }
}
