using TaskbarPop.Shell;

namespace TaskbarPop.Tests;

public class AppCatalogTests
{
    [Theory]
    [InlineData("https://gitforwindows.org/faq")]
    [InlineData("HTTP://example.com/")]
    [InlineData(@"{6D809377-6AF0-444B-8957-A3773F02200E}\Internet Download Manager\idman.chm")]
    [InlineData(@"C:\Tools\change-log.txt")]
    [InlineData(@"C:\Tools\readme.HTM")]
    [InlineData(@"C:\Tools\readme.html")]
    [InlineData(@"C:\Tools\site.url")]
    [InlineData(@"C:\Tools\manual.pdf")]
    [InlineData(@"C:\Tools\unins000.exe")]
    [InlineData(@"C:\Tools\LineUnInst.exe")]
    [InlineData(@"C:\Tools\Uninstall.exe")]
    public void Documents_links_and_uninstallers_are_hidden(string appId) => Assert.False(AppCatalog.IsApp(appId));

    [Theory]
    [InlineData("TaskbarPop.Group.browser")]
    [InlineData("TaskbarPop.Settings")]
    public void Own_groups_and_settings_are_hidden(string appId) => Assert.False(AppCatalog.IsApp(appId));

    [Theory]
    [InlineData("steam://rungameid/440")]
    [InlineData("Chrome")]
    [InlineData(@"C:\Example Games\Example Client\Client.exe")]
    [InlineData("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App")]
    [InlineData(@"C:\uninstallers\tool.exe")]
    public void Apps_are_listed(string appId) => Assert.True(AppCatalog.IsApp(appId));

    [Fact]
    public void Installed_apps_are_sorted_and_only_apps() => Sta.Run(() =>
    {
        var apps = AppCatalog.List();

        var explorer = Assert.Single(apps, a => a.AppId == "Microsoft.Windows.Explorer");
        Assert.Null(explorer.Path);
        Assert.NotEqual(explorer.AppId, explorer.Name);
        Assert.Equal(apps.Select(a => a.Name).Order(StringComparer.CurrentCulture), apps.Select(a => a.Name));
        Assert.DoesNotContain(apps, a => !AppCatalog.IsApp(a.AppId!));
    });
}
