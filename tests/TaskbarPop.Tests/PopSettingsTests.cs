using TaskbarPop.Core;

namespace TaskbarPop.Tests;

public class PopSettingsTests
{
    [Theory]
    [InlineData("Circle", "circle")]
    [InlineData("Fan", "fan")]
    [InlineData("Bare", "bare")]
    public void Saved_style_is_read_back(string styleName, string stored)
    {
        using var temp = new TempFolder();
        var path = temp.File(@"new\settings.json");
        var style = Enum.Parse<PopStyle>(styleName);

        PopSettings.SaveStyle(path, style);

        Assert.Equal($"{{ \"style\": \"{stored}\" }}\n", File.ReadAllText(path));
        Assert.Equal(style, PopSettings.Load(path).Style);
    }

    [Fact]
    public void Saving_replaces_the_old_file_and_leaves_no_temp_file()
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        PopSettings.SaveStyle(path, PopStyle.Fan);

        PopSettings.SaveStyle(path, PopStyle.Bare);

        Assert.Equal(PopStyle.Bare, PopSettings.Load(path).Style);
        Assert.Equal([path], Directory.GetFiles(temp.Path));
    }

    [Theory]
    [InlineData("")]
    [InlineData("{ \"style\": ")]
    [InlineData("[]")]
    [InlineData("{}")]
    [InlineData("{ \"style\": 1 }")]
    [InlineData("{ \"style\": \"1\" }")]
    [InlineData("{ \"style\": null }")]
    [InlineData("{ \"style\": \"\\ud800\" }")]
    [InlineData("{ \"style\": \"square\" }")]
    public void Broken_or_unknown_settings_fall_back_to_circle(string content)
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        File.WriteAllText(path, content);

        Assert.Equal(PopStyle.Circle, PopSettings.Load(path).Style);
    }

    [Theory]
    [InlineData("{ \"style\": \"fan\" }", "Fan", "Soft")]
    [InlineData("{ \"style\": \"fan\", \"feel\": \"jelly\" }", "Fan", "Soft")]
    [InlineData("{ \"style\": \"fan\", \"feel\": \"\\ud800\" }", "Fan", "Soft")]
    [InlineData("{ \"style\": 1, \"feel\": \"bouncy\" }", "Circle", "Bouncy")]
    [InlineData("{ \"style\": \"bare\", \"feel\": \"smooth\" }", "Bare", "Smooth")]
    [InlineData("{", "Circle", "Soft")]
    public void Style_and_feel_are_read_separately(string content, string style, string feel)
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        File.WriteAllText(path, content);

        Assert.Equal(new PopSettings(Enum.Parse<PopStyle>(style), Enum.Parse<PopFeel>(feel)), PopSettings.Load(path));
    }

    [Theory]
    [InlineData("Smooth", "smooth")]
    [InlineData("Soft", "soft")]
    [InlineData("Bouncy", "bouncy")]
    public void Saving_the_feel_changes_nothing_else(string feelName, string stored)
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        var feel = Enum.Parse<PopFeel>(feelName);
        // 另一個程序剛改成扇形底板。
        PopSettings.SaveStyle(path, PopStyle.Fan);

        PopSettings.SaveFeel(path, feel);

        Assert.Equal($"{{ \"style\": \"fan\", \"feel\": \"{stored}\" }}\n", File.ReadAllText(path));
        Assert.Equal(new PopSettings(PopStyle.Fan, feel), PopSettings.Load(path));
        Assert.Equal([path], Directory.GetFileSystemEntries(temp.Path));
    }

    [Theory]
    [InlineData("{ \"style\": \"fan\" }", "Fan", "System")]
    [InlineData("{ \"style\": \"fan\", \"theme\": \"x\" }", "Fan", "System")]
    [InlineData("{ \"style\": \"fan\", \"theme\": 1 }", "Fan", "System")]
    [InlineData("{ \"style\": \"fan\", \"theme\": \"system\" }", "Fan", "System")]
    [InlineData("{ \"style\": \"fan\", \"theme\": \"light\" }", "Fan", "Light")]
    [InlineData("{ \"style\": \"x\", \"theme\": \"dark\" }", "Circle", "Dark")]
    [InlineData("{", "Circle", "System")]
    public void Theme_is_read_separately_and_defaults_to_system(string content, string style, string theme)
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        File.WriteAllText(path, content);

        Assert.Equal(new PopSettings(Enum.Parse<PopStyle>(style), PopFeel.Soft, Enum.Parse<ThemeChoice>(theme)), PopSettings.Load(path));
    }

    [Theory]
    [InlineData("System", "system")]
    [InlineData("Light", "light")]
    [InlineData("Dark", "dark")]
    public void Saving_the_theme_changes_nothing_else_and_other_fields_keep_it(string themeName, string stored)
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        File.WriteAllText(path, """{ "style": "fan", "theme": "x", "note": { "字": [1, 2.0] }, "feel": "bouncy" }""");

        PopSettings.SaveTheme(path, Enum.Parse<ThemeChoice>(themeName));

        Assert.Equal($$$"""{ "style": "fan", "theme": "{{{stored}}}", "note": { "字": [1, 2.0] }, "feel": "bouncy" }""" + "\n", File.ReadAllText(path));

        PopSettings.SaveStyle(path, PopStyle.Bare);
        PopSettings.SaveFeel(path, PopFeel.Smooth);

        Assert.Equal($$$"""{ "style": "bare", "theme": "{{{stored}}}", "note": { "字": [1, 2.0] }, "feel": "smooth" }""" + "\n", File.ReadAllText(path));
        Assert.Equal([path], Directory.GetFileSystemEntries(temp.Path));
    }

    [Theory]
    [InlineData("{ \"style\": \"fan\" }", "Fan", "System")]
    [InlineData("{ \"style\": \"fan\", \"language\": \"xx\" }", "Fan", "System")]
    [InlineData("{ \"style\": \"fan\", \"language\": 5 }", "Fan", "System")]
    [InlineData("{ \"style\": \"fan\", \"language\": \"system\" }", "Fan", "System")]
    [InlineData("{ \"style\": \"fan\", \"language\": \"zh-Hant\" }", "Fan", "ZhHant")]
    [InlineData("{ \"style\": \"x\", \"language\": \"en\" }", "Circle", "En")]
    [InlineData("{ \"style\": \"fan\", \"language\": \"zh-Hans\" }", "Fan", "ZhHans")]
    [InlineData("{ \"style\": \"fan\", \"language\": \"ja\" }", "Fan", "Ja")]
    [InlineData("{ \"style\": \"fan\", \"language\": \"ko\" }", "Fan", "Ko")]
    [InlineData("{ \"style\": \"fan\", \"language\": \"es\" }", "Fan", "Es")]
    [InlineData("{ \"style\": \"fan\", \"language\": \"pt-BR\" }", "Fan", "PtBr")]
    [InlineData("{ \"style\": \"fan\", \"language\": \"fr\" }", "Fan", "Fr")]
    [InlineData("{ \"style\": \"fan\", \"language\": \"de\" }", "Fan", "De")]
    [InlineData("{ \"style\": \"fan\", \"language\": \"zh\" }", "Fan", "System")]
    [InlineData("{ \"style\": \"fan\", \"language\": \"pt\" }", "Fan", "System")]
    [InlineData("{ \"style\": \"fan\", \"language\": \"JA\" }", "Fan", "System")]
    [InlineData("{", "Circle", "System")]
    public void Language_is_read_separately_and_defaults_to_system(string content, string style, string language)
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        File.WriteAllText(path, content);

        Assert.Equal(
            new PopSettings(Enum.Parse<PopStyle>(style), PopFeel.Soft, ThemeChoice.System, Enum.Parse<LanguageChoice>(language)),
            PopSettings.Load(path));
    }

    [Theory]
    [InlineData("System", "system")]
    [InlineData("ZhHant", "zh-Hant")]
    [InlineData("En", "en")]
    [InlineData("ZhHans", "zh-Hans")]
    [InlineData("Ja", "ja")]
    [InlineData("Ko", "ko")]
    [InlineData("Es", "es")]
    [InlineData("PtBr", "pt-BR")]
    [InlineData("Fr", "fr")]
    [InlineData("De", "de")]
    public void Saving_the_language_changes_nothing_else_and_other_fields_keep_it(string languageName, string stored)
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        File.WriteAllText(path, """{ "style": "fan", "language": "x", "note": { "字": [1, 2.0] }, "feel": "bouncy", "theme": "dark" }""");

        PopSettings.SaveLanguage(path, Enum.Parse<LanguageChoice>(languageName));

        Assert.Equal(
            $$$"""{ "style": "fan", "language": "{{{stored}}}", "note": { "字": [1, 2.0] }, "feel": "bouncy", "theme": "dark" }""" + "\n",
            File.ReadAllText(path));

        PopSettings.SaveTheme(path, ThemeChoice.Light);

        Assert.Equal(
            $$$"""{ "style": "fan", "language": "{{{stored}}}", "note": { "字": [1, 2.0] }, "feel": "bouncy", "theme": "light" }""" + "\n",
            File.ReadAllText(path));
        Assert.Equal([path], Directory.GetFileSystemEntries(temp.Path));
    }

    [Theory]
    [InlineData(null, "Circle", "Switch")]
    [InlineData("{ \"style\": \"fan\" }", "Fan", "Switch")]
    [InlineData("{ \"style\": \"fan\", \"whenRunning\": \"x\" }", "Fan", "Switch")]
    [InlineData("{ \"style\": \"fan\", \"whenRunning\": true }", "Fan", "Switch")]
    [InlineData("{ \"style\": \"fan\", \"whenRunning\": \"Launch\" }", "Fan", "Switch")]
    [InlineData("{ \"style\": \"fan\", \"whenRunning\": \"switch\" }", "Fan", "Switch")]
    [InlineData("{ \"style\": \"fan\", \"whenRunning\": \"launch\" }", "Fan", "Launch")]
    [InlineData("{ \"style\": \"x\", \"whenRunning\": \"launch\" }", "Circle", "Launch")]
    [InlineData("{", "Circle", "Switch")]
    public void When_running_is_read_separately_and_defaults_to_switch(string? content, string style, string whenRunning)
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        if (content is not null)
            File.WriteAllText(path, content);

        Assert.Equal(
            new PopSettings(
                Enum.Parse<PopStyle>(style), PopFeel.Soft, ThemeChoice.System, LanguageChoice.System, Enum.Parse<RunningChoice>(whenRunning)),
            PopSettings.Load(path));
    }

    [Theory]
    [InlineData("Switch", "switch")]
    [InlineData("Launch", "launch")]
    public void Saving_when_running_changes_nothing_else_and_other_fields_keep_it(string choiceName, string stored)
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        File.WriteAllText(
            path, """{ "style": "fan", "whenRunning": "x", "note": { "字": [1, 2.0] }, "feel": "bouncy", "theme": "dark", "language": "ja" }""");

        PopSettings.SaveWhenRunning(path, Enum.Parse<RunningChoice>(choiceName));

        Assert.Equal(
            $$$"""{ "style": "fan", "whenRunning": "{{{stored}}}", "note": { "字": [1, 2.0] }, "feel": "bouncy", "theme": "dark", "language": "ja" }""" + "\n",
            File.ReadAllText(path));

        PopSettings.SaveTheme(path, ThemeChoice.Light);

        Assert.Equal(
            $$$"""{ "style": "fan", "whenRunning": "{{{stored}}}", "note": { "字": [1, 2.0] }, "feel": "bouncy", "theme": "light", "language": "ja" }""" + "\n",
            File.ReadAllText(path));
        Assert.Equal([path], Directory.GetFileSystemEntries(temp.Path));
    }

    [Theory]
    [InlineData(null, "Circle", "On")]
    [InlineData("{ \"style\": \"fan\" }", "Fan", "On")]
    [InlineData("{ \"style\": \"fan\", \"autoUpdate\": \"x\" }", "Fan", "On")]
    [InlineData("{ \"style\": \"fan\", \"autoUpdate\": false }", "Fan", "On")]
    [InlineData("{ \"style\": \"fan\", \"autoUpdate\": \"Off\" }", "Fan", "On")]
    [InlineData("{ \"style\": \"fan\", \"autoUpdate\": \"on\" }", "Fan", "On")]
    [InlineData("{ \"style\": \"fan\", \"autoUpdate\": \"off\" }", "Fan", "Off")]
    [InlineData("{ \"style\": \"x\", \"autoUpdate\": \"off\" }", "Circle", "Off")]
    [InlineData("{", "Circle", "On")]
    public void Auto_update_is_read_separately_and_defaults_to_on(string? content, string style, string autoUpdate)
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        if (content is not null)
            File.WriteAllText(path, content);

        Assert.Equal(
            new PopSettings(Enum.Parse<PopStyle>(style), PopFeel.Soft, AutoUpdate: Enum.Parse<AutoUpdateChoice>(autoUpdate)),
            PopSettings.Load(path));
    }

    [Theory]
    [InlineData("On", "on")]
    [InlineData("Off", "off")]
    public void Saving_auto_update_changes_nothing_else_and_other_fields_keep_it(string choiceName, string stored)
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        File.WriteAllText(path, """{ "style": "fan", "autoUpdate": "x", "note": { "字": [1, 2.0] }, "whenRunning": "launch" }""");

        PopSettings.SaveAutoUpdate(path, Enum.Parse<AutoUpdateChoice>(choiceName));

        Assert.Equal(
            $$$"""{ "style": "fan", "autoUpdate": "{{{stored}}}", "note": { "字": [1, 2.0] }, "whenRunning": "launch" }""" + "\n",
            File.ReadAllText(path));

        PopSettings.SaveWhenRunning(path, RunningChoice.Switch);

        Assert.Equal(
            $$$"""{ "style": "fan", "autoUpdate": "{{{stored}}}", "note": { "字": [1, 2.0] }, "whenRunning": "switch" }""" + "\n",
            File.ReadAllText(path));
        Assert.Equal([path], Directory.GetFileSystemEntries(temp.Path));
    }

    [Fact]
    public void Unreadable_file_is_not_mistaken_for_the_defaults()
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        Assert.Equal(new PopSettings(PopStyle.Circle, PopFeel.Soft), PopSettings.TryLoad(path));

        File.WriteAllText(path, "{ \"style\": \"fan\" }");
        using (new HeldFile(path, FileShare.None))
        {
            Assert.Null(PopSettings.TryLoad(path));
            Assert.Equal(new PopSettings(PopStyle.Circle, PopFeel.Soft), PopSettings.Load(path));
        }
        Assert.Equal(new PopSettings(PopStyle.Fan, PopFeel.Soft), PopSettings.TryLoad(path));
    }

    [Theory]
    [InlineData("{ \"style\": ")]
    [InlineData("[1]")]
    [InlineData("")]
    public void Broken_file_is_backed_up_before_it_is_replaced(string content)
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        File.WriteAllText(path, content);

        PopSettings.SaveFeel(path, PopFeel.Bouncy);

        Assert.Equal("{ \"feel\": \"bouncy\" }\n", File.ReadAllText(path));
        var backup = Assert.Single(Directory.GetFiles(temp.File("backups")));
        Assert.Matches(@"^settings-[0-9]{8}-[0-9]{6}\.json\z", Path.GetFileName(backup));
        Assert.Equal(content, File.ReadAllText(backup));
    }

    [Fact]
    public void Broken_file_stays_when_it_cannot_be_backed_up()
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        File.WriteAllText(path, "{");
        File.WriteAllText(temp.File("backups"), "backups 是檔案，不能當資料夾");

        Assert.ThrowsAny<IOException>(() => PopSettings.SaveStyle(path, PopStyle.Fan));

        Assert.Equal("{", File.ReadAllText(path));
    }

    [Theory]
    [InlineData(FileShare.ReadWrite | FileShare.Delete)]
    [InlineData(FileShare.None)]
    public void File_in_use_for_a_moment_is_still_saved(FileShare share)
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        File.WriteAllText(path, "{ \"style\": \"fan\" }");
        using var held = new HeldFile(path, share);

        PopSettings.SaveFeel(path, PopFeel.Bouncy, held.Dispose);

        Assert.Equal("{ \"style\": \"fan\", \"feel\": \"bouncy\" }\n", File.ReadAllText(path));
        Assert.Equal([path], Directory.GetFileSystemEntries(temp.Path));
    }

    [Theory]
    [InlineData(true, "{ \"style\": \"fan\", \"feel\": \"bouncy\", \"note\": 1 }")]
    [InlineData(false, "{ \"style\": \"bare\", \"feel\": \"smooth\", \"note\": 1 }")]
    public void Other_field_changed_while_waiting_is_kept(bool savesStyle, string expected)
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        File.WriteAllText(path, "{ \"style\": \"circle\", \"feel\": \"soft\" }");
        using var held = new HeldFile(path);
        // 等待時，展開端或使用者改了另一欄。
        void ChangeTheOther()
        {
            File.WriteAllText(path, savesStyle
                ? "{ \"style\": \"circle\", \"feel\": \"bouncy\", \"note\": 1 }"
                : "{ \"style\": \"bare\", \"feel\": \"soft\", \"note\": 1 }");
            held.Dispose();
        }

        if (savesStyle)
            PopSettings.SaveStyle(path, PopStyle.Fan, ChangeTheOther);
        else
            PopSettings.SaveFeel(path, PopFeel.Smooth, ChangeTheOther);

        Assert.Equal(expected + "\n", File.ReadAllText(path));
    }

    [Fact]
    public void Broken_file_in_use_is_backed_up_once()
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        File.WriteAllText(path, "{");
        using var held = new HeldFile(path);
        var retries = 0;

        PopSettings.SaveFeel(path, PopFeel.Bouncy, () =>
        {
            retries++;
            held.Dispose();
        });

        Assert.Equal(1, retries);
        Assert.Equal("{ \"feel\": \"bouncy\" }\n", File.ReadAllText(path));
        Assert.Equal("{", File.ReadAllText(Assert.Single(Directory.GetFiles(temp.File("backups")))));
    }

    [Fact]
    public void File_that_stays_in_use_is_left_alone()
    {
        using var temp = new TempFolder();
        var path = temp.File("settings.json");
        File.WriteAllText(path, "{ \"style\": \"fan\" }");
        var retries = 0;
        using (new HeldFile(path))
        {
            var problem = Record.Exception(() => PopSettings.SaveFeel(path, PopFeel.Bouncy, () => retries++));
            Assert.Equal("檔案正在被其他程式使用，或沒有寫入權限。", SafeFile.Reason(problem!));
        }

        Assert.InRange(retries, 1, 100);
        Assert.Equal("{ \"style\": \"fan\" }", File.ReadAllText(path));
        Assert.Equal([path], Directory.GetFileSystemEntries(temp.Path));
    }

    [Fact]
    public void Missing_file_falls_back_to_circle()
    {
        using var temp = new TempFolder();

        Assert.Equal(PopStyle.Circle, PopSettings.Load(temp.File("settings.json")).Style);
        Assert.Equal(PopStyle.Circle, PopSettings.Load(temp.File(@"no\settings.json")).Style);
    }
}
