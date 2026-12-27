using TaskbarPop.Core;

namespace TaskbarPop.Tests;

public class GroupFileNamesTests
{
    private static PopGroup Group(string id, string name) => new(id, name, [new PopItem("A", "a", null)]);

    [Fact]
    public void Invalid_characters_become_underscores() =>
        Assert.Equal("a_b_c_開發", GroupFileNames.Sanitize("a/b:c?開發"));

    [Fact]
    public void Only_clashing_names_get_the_id()
    {
        var names = GroupFileNames.For([Group("one", "A/B"), Group("two", "a:b"), Group("dev", "開發")]);

        Assert.Equal("A_B (one)", names["one"]);
        Assert.Equal("a_b (two)", names["two"]);
        Assert.Equal("開發", names["dev"]);
    }

    [Fact]
    public void Name_that_already_looks_suffixed_stays_unique()
    {
        var names = GroupFileNames.For([Group("a", "X"), Group("b", "X"), Group("c", "X (a)")]);

        Assert.Equal(["X (a) (a)", "X (a) (c)", "X (b)"], names.Values.Order(StringComparer.Ordinal));
    }
}
