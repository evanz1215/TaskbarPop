using TaskbarPop.Core;

namespace TaskbarPop.Tests;

public sealed class GroupStoreTests : IDisposable
{
    private readonly TempFolder _temp = new();

    private string FilePath => _temp.File("groups.json");

    public void Dispose() => _temp.Dispose();

    private void Write(string id, int minute)
    {
        File.WriteAllText(FilePath, $$"""{ "groups": [ { "id": "{{id}}", "items": [ { "appId": "x" } ] } ] }""");
        File.SetLastWriteTimeUtc(FilePath, new DateTime(2026, 1, 1, 0, minute, 0, DateTimeKind.Utc));
    }

    [Fact]
    public void Reads_again_only_after_the_file_changed()
    {
        Write("aaa", 1);
        var store = new GroupStore(FilePath);

        Assert.True(store.Refresh());
        Assert.Equal("aaa", store.Config.Groups.Single().Id);
        Assert.False(store.Refresh());

        Write("bbb", 2);
        Assert.True(store.Refresh());
        Assert.Equal("bbb", store.Config.Groups.Single().Id);
    }

    [Theory]
    [InlineData("""{ "groups": [ { "id": "empty", "items": [] } ] }""")]
    [InlineData("""{ "groups": [ { "id": "empty", "items": [] }, { "id": "Bad" } ] }""")]
    [InlineData("""{ "groups": [] }""")]
    public void File_with_only_empty_groups_is_not_read_again(string content)
    {
        File.WriteAllText(FilePath, content);
        var store = new GroupStore(FilePath);

        Assert.True(store.Refresh());
        Assert.False(store.Refresh());
        Assert.Empty(store.Config.Groups);
    }

    [Fact]
    public void Missing_or_unusable_file_is_tried_again_every_time()
    {
        var store = new GroupStore(FilePath);
        Assert.True(store.Refresh());
        Assert.Empty(store.Config.Groups);
        Assert.StartsWith("讀不到 groups.json：", store.Config.Errors.Single());

        File.WriteAllText(FilePath, "{");
        Assert.True(store.Refresh());
        Assert.True(store.Refresh());

        Write("aaa", 1);
        Assert.True(store.Refresh());
        Assert.Equal("aaa", store.Config.Groups.Single().Id);
        Assert.Empty(store.Config.Errors);
    }
}
