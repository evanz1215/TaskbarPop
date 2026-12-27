using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using TaskbarPop.Core;
using TaskbarPop.Settings;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

// 存檔失敗會寫 error.log。
[Collection(AppPaths.HomeVariable)]
public sealed class LookPageTests : IDisposable
{
    private readonly TempFolder _temp = new();
    private readonly SettingsFiles _files;
    private readonly TestHome _home;
    private readonly List<string> _notices = [];

    public LookPageTests()
    {
        _home = new TestHome(_temp);
        _files = new SettingsFiles(
            _temp.File("groups.json"), _temp.File("settings.json"), _temp.File("shortcuts"), _temp.File("icons"), _temp.File("TaskbarPop.exe"));
    }

    public void Dispose()
    {
        _home.Dispose();
        _temp.Dispose();
    }

    /// <param name="apps">每個群組各有幾個 App。</param>
    private void Run(string? settings, int[] apps, Action<LookPage, GroupsSession> test) => Ui.Run(() =>
    {
        if (settings is not null)
            File.WriteAllText(_files.Settings, settings);
        var document = GroupDocument.Load(_files.Groups);
        for (var g = 0; g < apps.Length; g++)
        {
            var id = document.AddGroup($"群組{g}")!;
            for (var i = 0; i < apps[g]; i++)
                document.AddItem(id, new PopItem($"App{g}-{i}", null, $@"D:\x\{g}-{i}.exe"));
        }
        document.Save();
        var session = new GroupsSession(_files, _ => Task.FromResult(PinState.Unknown));
        session.Open();
        var look = new LookSettings(_files.Settings);
        var page = new LookPage(session, look, new LiveTexts(), new StaThread("測試"));
        page.Noticed += n => _notices.Add(n.Text);
        page.Measure(new Size(680, 560));
        page.Arrange(new Rect(0, 0, 680, 560));
        page.UpdateLayout();
        try
        {
            page.Enter();
            test(page, session);
        }
        finally
        {
            look.Dispose();
            session.Close();
        }
    });

    private static List<RadioButton> Choices(LookPage page, string name) => [.. ((Panel)page.FindName(name)).Children.Cast<RadioButton>()];

    /// <summary>選到的風格與手感；每一組都剛好選一個。</summary>
    private static string Chosen(LookPage page) =>
        string.Join("+", new[] { "Styles", "Feels" }.Select(name => (string)Choices(page, name).Single(c => c.IsChecked == true).Content));

    private static void Settled(LookPage page) =>
        Ui.Until(() => page.Stage is { View: not null, IsPlaying: false }, "預覽播完");

    [Fact]
    public void Defaults_are_shown_and_opening_the_page_writes_nothing() => Run(null, [1], (page, _) =>
    {
        Assert.Equal("圓形底+絲滑微彈", Chosen(page));
        Assert.False(File.Exists(_files.Settings));
    });

    [Theory]
    [InlineData("Styles", 0, "circle", "smooth")]
    [InlineData("Styles", 1, "fan", "smooth")]
    [InlineData("Feels", 1, "bare", "soft")]
    [InlineData("Feels", 2, "bare", "bouncy")]
    public void Choosing_saves_only_that_field(string part, int index, string style, string feel) =>
        Run("{ \"style\": \"bare\", \"feel\": \"smooth\", \"note\": 1 }", [1], (page, _) =>
        {
            Assert.Equal("只有圖示+絲滑", Chosen(page));

            Choices(page, part)[index].IsChecked = true;

            Assert.Equal($"{{ \"style\": \"{style}\", \"feel\": \"{feel}\", \"note\": 1 }}\n", File.ReadAllText(_files.Settings));
            Assert.Empty(_notices);
        });

    private static string ChosenTheme(LookPage page) => (string)Choices(page, "Themes").Single(c => c.IsChecked == true).Content;

    [Theory]
    [InlineData("dark", "深色", 1, "light", 0xEE)]
    [InlineData("light", "淺色", 2, "dark", 0x20)]
    public void Choosing_a_theme_saves_only_the_theme_and_changes_the_preview(string before, string shown, int index, string stored, byte taskbar) =>
        Run($"{{ \"style\": \"bare\", \"theme\": \"{before}\", \"note\": 1, \"feel\": \"smooth\" }}", [1], (page, _) =>
        {
            Assert.Equal(shown, ChosenTheme(page));
            Settled(page);

            Choices(page, "Themes")[index].IsChecked = true;

            Assert.Equal($"{{ \"style\": \"bare\", \"theme\": \"{stored}\", \"note\": 1, \"feel\": \"smooth\" }}\n", File.ReadAllText(_files.Settings));
            Assert.Equal("只有圖示+絲滑", Chosen(page));
            Assert.Empty(_notices);
            Settled(page);
            var bar = page.Stage.Children.OfType<Border>().Single();
            Assert.Equal(Color.FromRgb(taskbar, taskbar, taskbar), ((SolidColorBrush)bar.Background).Color);
        });

    [Fact]
    public void Theme_follows_the_system_by_default_and_the_file_afterwards() => Run(null, [1], (page, _) =>
    {
        Assert.Equal("跟隨系統", ChosenTheme(page));

        PopSettings.SaveTheme(_files.Settings, ThemeChoice.Light);

        Ui.Until(() => ChosenTheme(page) == "淺色", "畫面跟著檔案更新");
    });

    [Fact]
    public void A_style_changed_elsewhere_is_shown_and_survives_choosing_a_feel() => Run(null, [1], (page, _) =>
    {
        PopSettings.SaveStyle(_files.Settings, PopStyle.Fan);
        Ui.Until(() => Chosen(page) == "扇形底板+絲滑微彈", "畫面跟著檔案更新");

        // 檔案剛改好、畫面還沒更新時就選。
        PopSettings.SaveStyle(_files.Settings, PopStyle.Bare);
        Choices(page, "Feels")[2].IsChecked = true;

        Assert.Equal("{ \"style\": \"bare\", \"feel\": \"bouncy\" }\n", File.ReadAllText(_files.Settings));
        Assert.Equal("只有圖示+Q 彈", Chosen(page));
    });

    [Fact]
    public void A_choice_that_cannot_be_saved_is_reported_and_undone() => Run("{ \"style\": \"fan\" }", [1], (page, _) =>
    {
        File.SetAttributes(_files.Settings, FileAttributes.ReadOnly);
        try { Choices(page, "Styles")[2].IsChecked = true; }
        finally { File.SetAttributes(_files.Settings, FileAttributes.Normal); }

        Assert.Equal("沒有存下來：檔案正在被其他程式使用，或沒有寫入權限。", Assert.Single(_notices));
        Assert.Contains("System.UnauthorizedAccessException", TestHome.ErrorLog);
        Assert.Equal("扇形底板+絲滑微彈", Chosen(page));
        Assert.Equal("{ \"style\": \"fan\" }", File.ReadAllText(_files.Settings));
    });

    [Fact]
    public void Preview_shows_the_selected_group_up_to_six_apps() => Run(null, [2, 8], (page, session) =>
    {
        Settled(page);
        Assert.Equal(["App0-0", "App0-1"], page.Stage.View!.Items.Select(i => i.Item.Name));

        session.Select(session.Groups[1].Id);
        page.Enter();

        Ui.Until(() => page.Stage.View!.Items.Count == 6, "換成選到的群組");
        Assert.Equal(Enumerable.Range(0, 6).Select(i => $"App1-{i}"), page.Stage.View!.Items.Select(i => i.Item.Name));
    });

    [Fact]
    public void Preview_of_an_empty_group_uses_the_first_group_with_apps() => Run(null, [0, 3], (page, session) =>
    {
        Assert.Empty(session.Selected!.Items);
        Settled(page);
        Assert.Equal(["App1-0", "App1-1", "App1-2"], page.Stage.View!.Items.Select(i => i.Item.Name));
    });

    [Fact]
    public void Preview_without_any_app_shows_only_the_taskbar() => Run(null, [1], (page, session) =>
    {
        // 先有內容再拿掉，才分得出是真的清掉了還是還沒畫。
        Settled(page);
        Assert.Equal(2, page.Stage.Children.Count);
        session.RemoveItem(0);
        page.Enter();

        Ui.Until(() => page.Stage.View is null, "清掉預覽");
        Assert.IsType<Border>(Assert.Single(page.Stage.Children));
    });

    [Theory]
    [InlineData(1)]
    [InlineData(6)]
    public void Preview_fits_between_the_edges_and_the_taskbar(int apps) => Run("{ \"style\": \"fan\" }", [apps], (page, _) =>
    {
        Settled(page);
        var view = page.Stage.View!;
        Assert.Equal(Matrix.Identity, view.PlatePose);
        foreach (var item in view.Items)
        {
            var at = item.TranslatePoint(new Point(FanItem.Radius, FanItem.Radius), page.Stage);
            // 扇形底板比項目再往外 7，外面還有 1 的邊。
            Assert.InRange(at.X, FanItem.Radius + 8, 372 - FanItem.Radius - 8);
            Assert.InRange(at.Y, FanItem.Radius + 8, 272 - FanItem.Radius);
            Assert.False(item.Focusable);
        }
        Assert.Equal(186, view.Items.Average(i => i.TranslatePoint(new Point(FanItem.Radius, FanItem.Radius), page.Stage).X), 1.0);
    });
}
