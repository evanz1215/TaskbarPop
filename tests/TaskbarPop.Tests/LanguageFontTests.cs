using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;
using TaskbarPop.Core;
using TaskbarPop.Settings;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

/// <summary>選的語言和 Windows 不同時，中日韓文字改用那種語言的字型。</summary>
[Collection(TestLanguage.Collection)]
public sealed class LanguageFontTests : IDisposable
{
    private const string Japanese = "Yu Gothic UI";

    private readonly TempFolder _temp = new();
    private readonly TestHome _home;
    private readonly TestLanguage _language = new();
    private readonly SettingsFiles _files;

    public LanguageFontTests()
    {
        _home = new TestHome(_temp);
        _files = new SettingsFiles(
            AppPaths.GroupsFile, AppPaths.SettingsFile, AppPaths.ShortcutsFolder, AppPaths.IconsFolder, _temp.File("TaskbarPop.exe"),
            _temp.File("start"));
        File.WriteAllText(_files.Exe, "");
        File.WriteAllText(_files.Groups, """
            {
              "groups": [
                { "id": "dev", "name": "Dev", "items": [ { "name": "A", "path": "D:\\x\\a.exe" }, { "name": "B", "path": "D:\\x\\b.exe" } ] },
                { "id": "empty", "name": "Nothing", "items": [] }
              ]
            }
            """);
    }

    public void Dispose()
    {
        _language.Dispose();
        _home.Dispose();
        _temp.Dispose();
    }

    private static void Save(string language) => File.WriteAllText(AppPaths.SettingsFile, $$"""{ "language": "{{language}}" }""");

    private static string SystemFont => SystemFonts.MessageFontFamily.Source;

    /* ---------- 決定字型 ---------- */

    [Theory]
    [InlineData("zh-TW", "ja", "Yu Gothic UI")]
    [InlineData("zh-TW", "zh-Hans", "Microsoft YaHei UI")]
    [InlineData("zh-TW", "ko", "Malgun Gothic")]
    [InlineData("zh-TW", "zh-Hant", null)]
    [InlineData("zh-TW", "system", null)]
    [InlineData("zh-TW", "en", null)]
    [InlineData("zh-TW", "de", null)]
    [InlineData("zh-CN", "zh-Hant", "Microsoft JhengHei UI")]
    [InlineData("zh-CN", "zh-Hans", null)]
    [InlineData("en-US", "zh-Hant", "Microsoft JhengHei UI")]
    [InlineData("en-US", "system", null)]
    [InlineData("it-IT", "ja", "Yu Gothic UI")]
    [InlineData("ja-JP", "ja", null)]
    [InlineData("ja-JP", "system", null)]
    [InlineData("ja-JP", "zh-Hant", "Microsoft JhengHei UI")]
    [InlineData("ko-KR", "ko", null)]
    public void Font_depends_on_the_language_and_on_windows(string windows, string language, string? expected)
    {
        CultureInfo.CurrentUICulture = CultureInfo.GetCultureInfo(windows);
        Save(language);

        Assert.Equal(expected, Languages.FontFor(Texts.Reload()));
    }

    /* ---------- 設定視窗 ---------- */

    /// <summary>畫面上每個文字控制項的字型，不含圖示。</summary>
    private static List<(string What, string Font)> FontsIn(DependencyObject root)
    {
        (root as UIElement)?.UpdateLayout();
        return
        [
            .. SettingsScreen.All<FrameworkElement>(root).Where(e => !IsSymbol(e)).SelectMany(e => e switch
            {
                TextBlock text => [(text.Text, text.FontFamily.Source)],
                Control control => [(control.GetType().Name, control.FontFamily.Source)],
                _ => Array.Empty<(string, string)>(),
            }),
        ];
    }

    /// <summary>圖示，以及控制項範本自己畫的箭頭與打勾。</summary>
    private static bool IsSymbol(FrameworkElement element) =>
        element is Glyph or TextBlock { Text: [>= '\uE000' and <= '\uF8FF'] };

    private static void AllUse(string font, DependencyObject root, params string[] including)
    {
        var fonts = FontsIn(root);
        Assert.Equal([], fonts.Where(f => f.Font != font));
        Assert.All(including, text => Assert.Contains((text, font), fonts));
        Assert.Equal(
            [], SettingsScreen.All<FrameworkElement>(root).Where(IsSymbol).Cast<TextBlock>().Select(t => t.FontFamily.Source)
                .Where(f => f != "Segoe Fluent Icons, Segoe MDL2 Assets"));
    }

    /// <summary>
    /// 和滑鼠停在上面時一樣產生工具提示。全透明而且不接收滑鼠，使用者的畫面上看不到。
    /// </summary>
    private static (string Text, string Font) TipOf(FrameworkElement element)
    {
        var tip = new ToolTip { Content = element.ToolTip, PlacementTarget = element, Opacity = 0, IsHitTestVisible = false };
        tip.IsOpen = true;
        try
        {
            tip.UpdateLayout();
            var text = Assert.Single(SettingsScreen.All<TextBlock>(tip));
            return (text.Text, text.FontFamily.Source);
        }
        finally
        {
            tip.IsOpen = false;
        }
    }

    /// <summary>下拉的內容，不打開也能產生；打開會抓住滑鼠。</summary>
    private static List<(string What, string Font)> OptionsOf(ComboBox choices)
    {
        choices.ApplyTemplate();
        var popup = (Popup)choices.Template.FindName("PART_Popup", choices);
        popup.Child.Measure(new Size(1000, 1000));
        popup.Child.Arrange(new Rect(popup.Child.DesiredSize));
        return FontsIn(popup.Child);
    }

    private static void EverythingUses(string font, SettingsScreen screen, Texts texts)
    {
        var page = screen.Groups();
        var list = (ListBox)page.FindName("GroupList");
        list.SelectedIndex = 1;
        AllUse(font, screen.Window, texts.GroupsPage, texts.ChangesApplyRightAway, texts.EmptyGroupHint, texts.ShowOnTaskbar);
        Assert.Equal((texts.AddAnAppFirst, font), TipOf((CheckBox)page.FindName("PinBox")));

        list.SelectedIndex = 0;
        AllUse(font, screen.Window, texts.AddApps, texts.BrowseFiles, texts.AppCount(2), "NameBox");
        var buttons = SettingsScreen.All<Button>(page).ToList();
        foreach (var tip in new[] { texts.DeleteGroup, texts.DragToReorder, texts.RemoveFromGroup })
            Assert.Equal((tip, font), TipOf(buttons.First(b => b.ToolTip as string == tip)));

        // 刪除群組會出現提示列，復原後和原本相同。
        SettingsScreen.Click(buttons.Single(b => b.ToolTip as string == texts.DeleteGroup));
        AllUse(font, screen.Find<Border>("NoticeBar"), texts.GroupDeleted("Dev"), texts.Undo);
        SettingsScreen.Click(screen.NoticeButton);

        screen.Look();
        AllUse(font, screen.Window, texts.StyleCircle, texts.StyleCircleHint, texts.PlayAgain);

        var choices = (ComboBox)screen.General().FindName("LanguageBox");
        AllUse(font, screen.Window, texts.LanguageLabel, texts.OpenFolder, texts.Off);
        var options = OptionsOf(choices);
        Assert.Equal([], options.Where(o => o.Font != font));
        Assert.Equal(
            [texts.UseSystemSetting, .. Languages.All.Select(l => l.Texts.OwnName)],
            options.Select(o => o.What).Where(w => w is not ("ScrollViewer" or "ScrollBar" or "ComboBoxItem" or "RepeatButton" or "Thumb")));
    }

    private void Run(Action<SettingsScreen> test) => Ui.Run(() =>
    {
        using var screen = new SettingsScreen(_files);
        test(screen);
    });

    [Fact]
    public void Everything_in_the_window_follows_the_language_and_goes_back()
    {
        CultureInfo.CurrentUICulture = CultureInfo.GetCultureInfo("zh-TW");
        Save("zh-Hant");
        Run(screen =>
        {
            void Choose(int option) => ((ComboBox)screen.General().FindName("LanguageBox")).SelectedIndex = option;
            Assert.Equal([LanguageChoice.ZhHant, LanguageChoice.En, LanguageChoice.ZhHans, LanguageChoice.Ja], Languages.All.Take(4).Select(l => l.Choice));
            // 預設的字型剛好就是要換的字型時，下面的比對就沒有意義。
            Assert.NotEqual(Japanese, SystemFont);
            EverythingUses(SystemFont, screen, Languages.TextsFor(LanguageChoice.ZhHant));

            Choose(4);
            EverythingUses(Japanese, screen, Languages.TextsFor(LanguageChoice.Ja));

            Choose(3);
            EverythingUses("Microsoft YaHei UI", screen, Languages.TextsFor(LanguageChoice.ZhHans));

            foreach (var (option, language) in new[] { (1, LanguageChoice.ZhHant), (2, LanguageChoice.En), (0, LanguageChoice.ZhHant) })
            {
                Choose(4);
                Choose(option);
                EverythingUses(SystemFont, screen, Languages.TextsFor(language));
            }
        });
    }

    [Fact]
    public void Window_opens_with_the_font_of_the_saved_language()
    {
        CultureInfo.CurrentUICulture = CultureInfo.GetCultureInfo("zh-TW");
        Save("ja");
        Run(screen => EverythingUses(Japanese, screen, Languages.TextsFor(LanguageChoice.Ja)));
    }

    [Fact]
    public void Picker_uses_the_font_of_the_window()
    {
        CultureInfo.CurrentUICulture = CultureInfo.GetCultureInfo("zh-TW");
        Save("ja");
        // 不顯示視窗，搜尋框才不會拿到焦點。
        Ui.Run(() =>
        {
            using var screen = new SettingsScreen(_files, show: false);
            var texts = Languages.TextsFor(LanguageChoice.Ja);
            SettingsScreen.Click((Button)screen.Groups().FindName("AddApp"));
            var picker = (AppPicker)screen.Find<ContentControl>("Overlay").Content;
            var shown = (ItemsControl)picker.FindName("AppList");
            Ui.Until(() => shown.ItemsSource is not null, "已安裝的 App 讀好", seconds: 60);
            var group = new PopGroup("dev", "Dev", [new PopItem("A", "id.A", null)]);
            picker.Show(new PickList([new PopItem("A", "id.A", null), new PopItem("C", "id.C", null)], group, new AppIcons(new StaThread("測試"))));
            picker.Measure(new Size(700, 480));
            picker.Arrange(new Rect(0, 0, 700, 480));

            AllUse(Japanese, picker, texts.AddAppsTo("Dev"), texts.SearchApps, texts.Added, texts.Cancel, texts.Add, texts.AppNotFound, "C");
        });
    }

    /* ---------- 右鍵選單 ---------- */

    private static string[] MenuFonts(ContextMenu menu)
    {
        menu.Measure(new Size(1000, 1000));
        return [.. SettingsScreen.All<TextBlock>(menu).Select(t => t.FontFamily.Source).Prepend(menu.FontFamily.Source).Distinct()];
    }

    [Fact]
    public void Menus_follow_the_language_the_next_time_they_open() => Sta.Run(() =>
    {
        CultureInfo.CurrentUICulture = CultureInfo.GetCultureInfo("zh-TW");
        Save("zh-Hant");
        var theme = new PopTheme(false, Colors.Blue);
        ContextMenu Tray() => PopMenu.CreateForTray(theme, () => { }, () => { });
        // 群組的選單在展開時就建好了，之後才換語言。
        var menu = PopMenu.Create(PopStyle.Fan, theme, _ => { }, () => { });
        // 按鍵文字也要用同一種字型。
        menu.OfferNewWindow(() => { });
        void Open() => menu.RaiseEvent(new RoutedEventArgs(ContextMenu.OpenedEvent));
        Assert.Equal([SystemFont], MenuFonts(menu));
        Assert.Equal([SystemFont], MenuFonts(Tray()));

        foreach (var (language, font) in new[]
        {
            ("ja", Japanese), ("en", SystemFont), ("ko", "Malgun Gothic"), ("zh-Hans", "Microsoft YaHei UI"), ("system", SystemFont),
        })
        {
            Save(language);
            Open();
            Assert.Equal([font], MenuFonts(menu));
            Assert.Equal([font], MenuFonts(Tray()));
        }

        Save("ja");
        Texts.Reload();
        Assert.Equal([Japanese], MenuFonts(PopMenu.Create(PopStyle.Fan, theme, _ => { }, () => { })));
    });
}
