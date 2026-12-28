using TaskbarPop.Update;

namespace TaskbarPop.Tests;

public class UpdateVersionTests
{
    [Theory]
    [InlineData("1.1.0", "1.0.0", true)]
    [InlineData("1.10.0", "1.9.0", true)]
    [InlineData("1.0.10", "1.0.9", true)]
    [InlineData("2.0.0", "1.99.99", true)]
    [InlineData("1.1.0", "1.0.0+0123abc", true)]
    [InlineData("1.1.0", "1.1.0", false)]
    [InlineData("1.1.0", "1.1.0+0123abc", false)]
    [InlineData("1.0.0", "1.1.0", false)]
    [InlineData("1.9.0", "1.10.0", false)]
    [InlineData("abc", "1.0.0", false)]
    [InlineData("", "1.0.0", false)]
    [InlineData(null, "1.0.0", false)]
    [InlineData("2.0", "1.0.0", false)]
    [InlineData("2.0.0.0", "1.0.0", false)]
    [InlineData("2.0.0-beta", "1.0.0", false)]
    [InlineData("2.0.0+1", "1.0.0", false)]
    [InlineData("02.0.0", "1.0.0", false)]
    [InlineData("+2.0.0", "1.0.0", false)]
    [InlineData(" 2.0.0", "1.0.0", false)]
    [InlineData("2..0", "1.0.0", false)]
    [InlineData("99999999999.0.0", "1.0.0", false)]
    [InlineData("1.1.0", "abc", false)]
    public void Only_a_higher_version_is_newer(string? candidate, string current, bool expected) =>
        Assert.Equal(expected, UpdateVersion.IsNewer(candidate, current));

    [Fact]
    public void Current_version_is_the_one_in_the_project_file()
    {
        var project = System.Xml.Linq.XDocument.Load(Path.Combine(Repository.Root, "src", "TaskbarPop", "TaskbarPop.csproj"));

        Assert.Equal(project.Descendants("Version").Single().Value, UpdateVersion.Current);
    }
}
