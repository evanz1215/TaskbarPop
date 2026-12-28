using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using TaskbarPop.Core;
using TaskbarPop.Settings;
using TaskbarPop.Shell;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

[Collection(AppPaths.HomeVariable)]
public sealed class CustomIconsTests : IDisposable
{
    private readonly TempFolder _temp = new();
    private readonly TestHome _home;

    public CustomIconsTests() => _home = new TestHome(_temp);

    public void Dispose()
    {
        _home.Dispose();
        _temp.Dispose();
    }

    /// <summary>左半紅、右半藍。</summary>
    private static BitmapSource Wide(int width, int height)
    {
        var image = new CroppedBitmap(TestImages.Create(width, (x, _) => x < width / 2 ? Colors.Red : Colors.Blue), new Int32Rect(0, 0, width, height));
        image.Freeze();
        return image;
    }

    private string Save(string name, BitmapEncoder encoder, BitmapSource image, BitmapMetadata? metadata = null)
    {
        encoder.Frames.Add(BitmapFrame.Create(image, null, metadata, null));
        using var stream = File.Create(_temp.File(name));
        encoder.Save(stream);
        return stream.Name;
    }

    private static bool IsNear(Color a, Color b) => Math.Abs(a.R - b.R) + Math.Abs(a.G - b.G) + Math.Abs(a.B - b.B) + Math.Abs(a.A - b.A) < 24;

    [Theory]
    [InlineData("a.png")]
    [InlineData("a.JPG")]
    [InlineData("a.bmp")]
    public void Wide_image_is_centered_without_cropping(string name) => Sta.Run(() =>
    {
        BitmapEncoder encoder = Path.GetExtension(name).ToLowerInvariant() switch
        {
            ".png" => new PngBitmapEncoder(),
            ".bmp" => new BmpBitmapEncoder(),
            _ => new JpegBitmapEncoder { QualityLevel = 100 },
        };
        var file = Save(name, encoder, Wide(400, 200));

        var icon = CustomIcons.Import(file);
        // 原本的圖片之後不見也沒關係。
        File.Delete(file);
        var image = CustomIcons.Load(icon, 100)!;

        Assert.Equal((100, 100), (image.PixelWidth, image.PixelHeight));
        Assert.Equal([0, 0], new int[] { TestImages.At(image, 50, 20).A, TestImages.At(image, 50, 80).A });
        Assert.True(IsNear(Colors.Red, TestImages.At(image, 3, 50)), $"{TestImages.At(image, 3, 50)}");
        Assert.True(IsNear(Colors.Blue, TestImages.At(image, 96, 50)), $"{TestImages.At(image, 96, 50)}");
    });

    // 紅色在原圖的左邊；每種方向轉正後，紅色應該在哪一邊。
    [Theory]
    [InlineData(1, 10, 50)]
    [InlineData(2, 90, 50)]
    [InlineData(3, 90, 50)]
    [InlineData(4, 10, 50)]
    [InlineData(5, 50, 10)]
    [InlineData(6, 50, 10)]
    [InlineData(7, 50, 90)]
    [InlineData(8, 50, 90)]
    public void Photo_is_turned_upright(int orientation, int x, int y) => Sta.Run(() =>
    {
        var metadata = new BitmapMetadata("jpg");
        metadata.SetQuery("/app1/ifd/{ushort=274}", (ushort)orientation);
        var file = Save("photo.jpg", new JpegBitmapEncoder { QualityLevel = 100 }, Wide(400, 200), metadata);

        var image = CustomIcons.Load(CustomIcons.Import(file), 100)!;

        Assert.True(IsNear(Colors.Red, TestImages.At(image, x, y)), $"{TestImages.At(image, x, y)}");
        Assert.True(IsNear(Colors.Blue, TestImages.At(image, 99 - x, 99 - y)), $"{TestImages.At(image, 99 - x, 99 - y)}");
    });

    [Fact]
    public void Icons_and_programs_can_be_used() => Sta.Run(() =>
    {
        ShellIconTests.WriteIco(_temp.File("lime.ico"), TestImages.Solid(Colors.Lime, 256));
        Assert.Equal(Colors.Lime, TestImages.At(CustomIcons.Load(CustomIcons.Import(_temp.File("lime.ico")), 32)!, 16, 16));

        var explorer = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "explorer.exe");
        var image = CustomIcons.Load(CustomIcons.Import(explorer), 96)!;
        Assert.Contains(TestImages.Pixels(image), p => p != 0);
    });

    [Fact]
    public void Same_image_is_kept_once_and_repaired() => Sta.Run(() =>
    {
        var file = Save("a.png", new PngBitmapEncoder(), Wide(64, 64));
        var icon = CustomIcons.Import(file);
        var copy = Path.Combine(AppPaths.CustomIconsFolder, icon);
        File.WriteAllText(copy, "壞掉");
        Assert.Null(CustomIcons.Load(icon, 32));

        Assert.Equal(icon, CustomIcons.Import(file));

        Assert.NotNull(CustomIcons.Load(icon, 32));
        Assert.Equal([copy], Directory.GetFiles(AppPaths.CustomIconsFolder));
    });

    [Theory]
    [InlineData("missing.png")]
    [InlineData("missing.exe")]
    [InlineData("text.png")]
    [InlineData("empty.ico")]
    public void Files_that_cannot_be_used_are_refused(string name) => Sta.Run(() =>
    {
        if (!name.StartsWith("missing", StringComparison.Ordinal))
            File.WriteAllText(_temp.File(name), name.StartsWith("empty", StringComparison.Ordinal) ? "" : "text");

        Assert.ThrowsAny<Exception>(() => CustomIcons.Import(_temp.File(name)));
        Assert.False(Directory.Exists(AppPaths.CustomIconsFolder));
    });

    [Fact]
    public void App_uses_its_own_icon_until_the_image_is_gone() => Sta.Run(() =>
    {
        var icon = CustomIcons.Import(Save("a.png", new PngBitmapEncoder(), TestImages.Solid(Colors.Red)));
        var plain = new PopItem("網頁", null, "https://example.com");

        Assert.Equal(Colors.Red, TestImages.At(ShellIcon.Load(plain with { Icon = icon }, 32), 16, 16));

        File.Delete(Path.Combine(AppPaths.CustomIconsFolder, icon));
        Assert.Equal(TestImages.Pixels(ShellIcon.Load(plain, 32)), TestImages.Pixels(ShellIcon.Load(plain with { Icon = icon }, 32)));
    });

    private Color TaskbarIconAt(PopGroup group, int x, int y)
    {
        ShortcutWriter.Rebuild([group], [], _temp.File("TaskbarPop.exe"), AppPaths.ShortcutsFolder, AppPaths.IconsFolder);
        return IconFileAt(Path.Combine(AppPaths.IconsFolder, "dev.ico"), x, y);
    }

    // 直接讀檔案：同一個路徑，Windows 會沿用暫存的圖示，正式執行時靠 AppCatalog.RefreshIcons 請它重讀。
    private static Color IconFileAt(string path, int x, int y)
    {
        using var stream = new MemoryStream(File.ReadAllBytes(path));
        var frames = BitmapDecoder.Create(stream, BitmapCreateOptions.None, BitmapCacheOption.OnLoad).Frames;
        return TestImages.At(frames.Single(f => f.PixelWidth == 256), x, y);
    }

    [Theory]
    [InlineData(16)]
    [InlineData(48)]
    [InlineData(256)]
    public void Windows_can_read_the_marked_icon_file(int size) => Sta.Run(() =>
    {
        GroupIcon.WriteCustom(_temp.File("own.ico"), TestImages.Solid(Colors.Red));
        Assert.Equal(Colors.Red, TestImages.At(ShellIcon.LoadFromShell(_temp.File("own.ico"), size), size / 2, size / 2));
    });

    [Fact]
    public void Taskbar_icon_uses_the_group_image_or_the_app_images() => Sta.Run(() =>
    {
        var icon = CustomIcons.Import(Save("a.png", new PngBitmapEncoder(), TestImages.Solid(Colors.Red)));
        var app = new PopItem("App", null, @"D:\x\1.exe", Icon: icon);
        var plate = Color.FromRgb(0x2C, 0x2C, 0x2C);

        Assert.Equal(Colors.Red, TaskbarIconAt(new PopGroup("dev", "開發", [app], icon), 200, 200));
        Assert.Equal(Colors.Red, TaskbarIconAt(new PopGroup("dev", "開發", [app], "gone.png"), 76, 76));
        Assert.Equal(plate, TaskbarIconAt(new PopGroup("dev", "開發", [app]), 200, 200));
    });

    [Theory]
    [InlineData("\"abc-1.png\"", "abc-1.png")]
    [InlineData("\"../abc.png\"", null)]
    [InlineData("\"C:\\\\a.png\"", null)]
    [InlineData("\"abc.exe\"", null)]
    [InlineData("\"\"", null)]
    [InlineData("1", null)]
    [InlineData("null", null)]
    public void Only_a_file_name_is_accepted_in_the_groups_file(string value, string? expected)
    {
        var config = GroupConfigLoader.Parse(
            $$"""{ "groups": [ { "id": "a", "icon": {{value}}, "items": [ { "path": "x", "icon": {{value}} } ] }, { "id": "b", "icon": {{value}}, "items": [] } ] }""");

        Assert.Empty(config.Errors);
        Assert.Equal((expected, expected, expected), (config.Groups[0].Icon, config.Groups[0].Items[0].Icon, config.EmptyGroups[0].Icon));
    }

    [Fact]
    public void Changes_are_saved_and_the_taskbar_icon_follows() => Ui.Run(() =>
    {
        var files = new SettingsFiles(
            AppPaths.GroupsFile, AppPaths.SettingsFile, AppPaths.ShortcutsFolder, AppPaths.IconsFolder, _temp.File("TaskbarPop.exe"));
        const string Original = """{ "groups": [ { "id": "dev", "name": "開發", "items": [ { "path": "D:\\1.exe" }, { "path": "D:\\2.exe", "note": 1 } ] } ] }""";
        File.WriteAllText(files.Groups, Original);
        var red = Save("red.png", new PngBitmapEncoder(), TestImages.Solid(Colors.Red));
        var session = new GroupsSession(files, _ => Task.FromResult(PinState.Unknown));
        session.Open();
        Color Icon()
        {
            Assert.True(session.SaveNow());
            Assert.True(session.WaitForShortcuts(TimeSpan.FromSeconds(60)));
            return IconFileAt(Path.Combine(files.Icons, "dev.ico"), 200, 200);
        }
        try
        {
            // 複製圖片時順序又改了，還是要換到同一個 App。
            var before = session.Selected!;
            var changing = session.ChangeIconAsync(before, before.Items[1], 1, red);
            Assert.True(session.MoveItem(1, 0));
            Ui.Until(() => changing.IsCompleted, "換圖示");
            Assert.Equal([true, false], GroupConfigLoader.Load(SavedGroups()).Groups[0].Items.Select(i => i.Icon is not null));

            changing = session.ChangeIconAsync(session.Selected!, null, 0, red);
            Ui.Until(() => changing.IsCompleted, "換群組圖示");
            Assert.Equal(Colors.Red, Icon());

            session.RestoreIcon(session.Selected!, null, 0);
            session.RestoreIcon(session.Selected!, session.Selected!.Items[0], 0);
            Assert.NotEqual(Colors.Red, Icon());
            Assert.DoesNotContain("icon", File.ReadAllText(files.Groups));
            Assert.Contains("note", File.ReadAllText(files.Groups));
        }
        finally
        {
            session.Close();
        }

        string SavedGroups()
        {
            Assert.True(session.SaveNow());
            return files.Groups;
        }
    });
}
