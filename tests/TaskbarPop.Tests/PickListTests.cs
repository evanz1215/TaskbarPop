using TaskbarPop.Core;
using TaskbarPop.Settings;

namespace TaskbarPop.Tests;

public class PickListTests
{
    private static PopItem App(string name) => new(name, $"id.{name}", null);

    private static PickList ListFor(int inGroup, params string[] installed)
    {
        var items = Enumerable.Range(1, inGroup).Select(i => new PopItem($"有{i}", $"ID.有{i}", null)).ToList();
        return new PickList([.. installed.Select(App)], new PopGroup("dev", "開發", items), new AppIcons(null!));
    }

    [Fact]
    public void Apps_are_added_in_the_order_they_were_checked()
    {
        var list = ListFor(0, "A", "B", "C");
        var rows = list.Search("");
        Assert.Equal(("加入", false, "還可以加 12 個"), (list.AddText, list.CanAdd, list.Note));

        rows[2].IsChecked = true;
        rows[0].IsChecked = true;
        rows[1].IsChecked = true;
        rows[0].IsChecked = false;

        Assert.Equal(["C", "B"], list.Chosen.Select(a => a.Name));
        Assert.Equal(("加入 2 個", true, "還可以加 10 個"), (list.AddText, list.CanAdd, list.Note));
    }

    [Fact]
    public void Checks_survive_a_search()
    {
        var list = ListFor(0, "Visual Studio Code", "Discord", "小算盤");
        list.Search("CODE")[0].IsChecked = true;

        Assert.Equal(["小算盤"], list.Search(" 算 ").Select(r => r.Name));
        Assert.Empty(list.Search("zzz"));
        Assert.Equal([true, false, false], list.Search("").Select(r => r.IsChecked));
        Assert.Equal(["Visual Studio Code"], list.Chosen.Select(a => a.Name));
    }

    [Fact]
    public void Apps_already_in_the_group_stay_checked_and_cannot_change()
    {
        var list = ListFor(1, "有1", "A");
        var added = list.Search("")[0];

        added.IsChecked = false;

        Assert.Equal((true, false, "已加入"), (added.IsChecked, added.CanChange, added.Status));
        Assert.Equal((false, true, ""), (list.Search("")[1].IsChecked, list.Search("")[1].CanChange, list.Search("")[1].Status));
        Assert.Empty(list.Chosen);
    }

    [Fact]
    public void Other_apps_are_disabled_at_the_limit()
    {
        var list = ListFor(10, "A", "B", "C");
        var rows = list.Search("");
        var refreshed = 0;
        rows[2].PropertyChanged += (_, _) => refreshed++;

        rows[0].IsChecked = true;
        Assert.True(rows[2].CanChange);
        rows[1].IsChecked = true;
        Assert.Equal("已達 12 個上限", list.Note);
        Assert.Equal([true, true, false], rows.Select(r => r.CanChange));
        rows[2].IsChecked = true;
        Assert.Equal(["A", "B"], list.Chosen.Select(a => a.Name));

        rows[0].IsChecked = false;
        Assert.True(rows[2].CanChange);
        Assert.Equal(2, refreshed);
    }
}
