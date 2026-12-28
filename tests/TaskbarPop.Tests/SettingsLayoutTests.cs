using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using TaskbarPop.Core;
using TaskbarPop.Settings;
using TaskbarPop.UI;
using TaskbarPop.Update;

namespace TaskbarPop.Tests;

/// <summary>
/// 每種語言在螢幕外排版，文字不能被切掉，單字不能從中間斷開，按鈕不能重疊。
/// 環境變數 TASKBARPOP_SCREENS 是資料夾時，順便把每個畫面存成圖給人看。
/// </summary>
[Collection(TestLanguage.Collection)]
public sealed partial class SettingsLayoutTests : IDisposable
{
    private readonly TempFolder _temp = new();
    private readonly TestHome _home;
    private readonly TestLanguage _language = new();
    private readonly SettingsFiles _files;
    private readonly List<string> _problems = [];
    private string _case = "";
    private bool _dark;

    public SettingsLayoutTests()
    {
        _home = new TestHome(_temp);
        _files = new SettingsFiles(
            AppPaths.GroupsFile, AppPaths.SettingsFile, AppPaths.ShortcutsFolder, AppPaths.IconsFolder, _temp.File("TaskbarPop.exe"),
            _temp.File("start"), _temp.File(@"updates\state.json"));
        File.WriteAllText(_files.Exe, "");
    }

    public void Dispose()
    {
        _language.Dispose();
        _home.Dispose();
        SettingsScreen.DeleteWhenFree(_temp);
    }

    private static string Group(string id, string name, int apps) =>
        $$"""{ "id": "{{id}}", "name": "{{name}}", "items": [ {{string.Join(", ", Enumerable.Range(1, apps).Select(i => $$"""{ "name": "App {{i}}", "path": "D:\\x\\{{i}}.exe", "admin": {{(i == 1 ? "true" : "false")}} }"""))}} ] }""";

    private void Prepare(string language)
    {
        _case = $"{language}-720x520";
        File.WriteAllText(_files.Settings, $$"""{ "language": "{{language}}", "theme": "light" }""");
        File.WriteAllText(_files.Groups, $$"""{ "groups": [ {{Group("full", "Development", 12)}}, {{Group("some", "Chat", 2)}}, {{Group("empty", "Empty", 0)}} ] }""");
    }

    public static TheoryData<string> EveryLanguage => [.. Languages.All.Select(l => Languages.ValueOf(l.Choice))];

    /// <summary>這種語言最長的一句提示，不含系統給的原因與路徑。</summary>
    private static string LongestNotice(Texts texts) => new[]
    {
        texts.ChangedElsewhere, texts.PinAgainToRename, texts.CannotUnpin, texts.NoAnswerFromWindows, texts.PinnedGroupDeleted("Chat"),
        texts.FilesNotAdded("Chat"), texts.NotPinned("Chat"), texts.NotPinnedOpenFolder("Chat"), texts.NotUnpinned, texts.NotAllAdded(12, 11), texts.NotSaved(texts.BackupFailed(texts.FileInUse)),
        texts.ShortcutsNotUpdated(texts.FileInUse), texts.CannotOpenShortcutsFolder(texts.FileInUse),
    }.MaxBy(t => t.Length)!;

    [Theory]
    [MemberData(nameof(EveryLanguage))]
    public void No_text_is_cut_and_no_buttons_overlap(string language) => Ui.Run(() =>
    {
        Prepare(language);
        using (var screen = new SettingsScreen(_files, PinState.Pinned))
        {
            var root = (FrameworkElement)screen.Window.Content;
            // 每個畫面都用兩種大小各看一次：最小與預設。
            void CheckSizes(string name, FrameworkElement checkedPart, FrameworkElement? picture = null)
            {
                foreach (var (width, height) in new[] { (720, 520), (900, 640) })
                {
                    (screen.Window.Width, screen.Window.Height) = (width, height);
                    Ui.Settle();
                    Assert.Equal((width, height), (screen.Window.ActualWidth, screen.Window.ActualHeight));
                    _case = $"{language}-{width}x{height}";
                    Check(name, checkedPart, picture);
                }
            }

            var page = screen.Groups();
            var list = (ListBox)page.FindName("GroupList");
            Ui.Until(() => ((CheckBox)page.FindName("PinBox")).IsChecked == true, "查釘選狀態");
            CheckSizes("full-group", root);

            list.SelectedIndex = 1;
            // 查完釘選狀態才打開，否則會被查到的結果收起來。
            Ui.Until(() => ((CheckBox)page.FindName("PinBox")).IsChecked == true, "查釘選狀態");
            // 兩種平常不會同時出現的內容，直接打開來看放不放得下。
            UIElement[] extras = [(UIElement)page.FindName("PinWaiting"), (UIElement)page.FindName("PinInfo")];
            foreach (var extra in extras)
                extra.Visibility = Visibility.Visible;
            CheckSizes("some-apps", root);
            Assert.All(extras, extra => Assert.True(extra.IsVisible));
            foreach (var extra in extras)
                extra.Visibility = Visibility.Collapsed;

            list.SelectedIndex = 2;
            CheckSizes("empty-group", root);

            var stage = screen.Look().Stage;
            Ui.Until(() => stage is { View: not null, IsPlaying: false }, "預覽播完");
            CheckSizes("appearance", root);

            var general = screen.General();
            CheckSizes("general", root);
            // 最小的視窗要捲動才看得到最下面；開關關掉時文字的寬度不同，也一起看。
            var openWindows = (ToggleButton)general.FindName("OpenWindowsSwitch");
            Assert.True(openWindows.IsChecked);
            openWindows.IsChecked = false;
            (screen.Window.Width, screen.Window.Height) = (720, 520);
            Ui.Settle();
            SettingsScreen.All<ScrollViewer>(general).First().ScrollToEnd();
            Ui.Settle();
            _case = $"{language}-720x520";
            Check("general-bottom", root);
            var shown = SettingsScreen.All<TextBlock>(general).Select(t => t.Text).ToList();
            Assert.Contains(Texts.Current.SwitchToOpenWindows, shown);
            Assert.Contains(Texts.Current.SwitchToOpenWindowsHint, shown);

            list.SelectedIndex = 1;
            screen.Groups();
            var pin = (CheckBox)page.FindName("PinBox");
            Ui.Until(() => pin.IsChecked == true, "查釘選狀態");
            pin.IsChecked = false;
            Assert.NotNull(screen.Notice);
            CheckSizes("notice", screen.Find<Border>("NoticeBar"), root);
            // 最長的一句，配上兩種按鈕裡比較寬的「復原」。
            screen.Find<TextBlock>("NoticeText").Text = LongestNotice(Texts.Current);
            screen.NoticeButton.Content = Texts.Current.Undo;
            CheckSizes("notice-longest", screen.Find<Border>("NoticeBar"), root);
            SettingsScreen.Click(screen.NoticeButton);

            File.WriteAllText(_files.Groups, """{ "groups": [ { "id": "Not valid", "items": [] } ] }""");
            Ui.Until(() => ((UIElement)page.FindName("Problem")).IsVisible, "設定檔有錯");
            CheckSizes("errors", root);
            var many = string.Join(", ", Enumerable.Range(1, 30).Select(i => $$"""{ "id": "Not valid {{i}}", "items": [] }"""));
            File.WriteAllText(_files.Groups, $$"""{ "groups": [ {{many}} ] }""");
            Ui.Until(() => ((StackPanel)page.FindName("ProblemList")).Children.Count == 30, "三十個錯誤");
            CheckSizes("many-errors", root);

            File.WriteAllText(_files.Groups, """{ "groups": [] }""");
            Ui.Until(() => ((UIElement)page.FindName("NoGroups")).IsVisible, "沒有群組");
            CheckSizes("no-groups", root);
        }
        AssertNoProblems();
    });

    // 不打開選單，只在記憶體裡排版：打開的話會出現在真的螢幕上。
    [Theory]
    [InlineData("light")]
    [InlineData("dark")]
    public void Icon_menu_follows_the_theme(string theme) => Ui.Run(() =>
    {
        Prepare("zh-Hant");
        File.WriteAllText(_files.Settings, $$"""{ "language": "zh-Hant", "theme": "{{theme}}" }""");
        using var screen = new SettingsScreen(_files);
        var group = GroupConfigLoader.Load(_files.Groups).Groups[0];
        var menu = screen.Groups().IconMenu(group, group.Items[0], 0);

        menu.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        menu.Arrange(new Rect(menu.DesiredSize));
        menu.UpdateLayout();
        var image = new RenderTargetBitmap((int)Math.Ceiling(menu.ActualWidth), (int)Math.Ceiling(menu.ActualHeight), 96, 96, PixelFormats.Pbgra32);
        image.Render(menu);
        if (Environment.GetEnvironmentVariable("TASKBARPOP_SCREENS") is { Length: > 0 } folder)
            File.WriteAllBytes(Path.Combine(folder, $"icon-menu-{theme}.png"), TaskbarPop.Shell.Raster.EncodePng(image));

        Assert.Equal([Texts.Current.ChooseImage, Texts.Current.RestoreIcon], menu.Items.Cast<MenuItem>().Select(i => (string)i.Header));
        var text = SettingsScreen.All<TextBlock>(menu).First(t => t.Text == Texts.Current.ChooseImage);
        Assert.Equal(theme == "light", ((SolidColorBrush)text.Foreground).Color.R < 128);
        // 靠右的空白處是底色。
        Assert.Equal(theme == "light", TestImages.At(image, image.PixelWidth - 14, image.PixelHeight / 2).R > 128);
    });

    /// <summary>一般頁的 11 種更新狀態；開關關掉時，下載好的新版不會自動安裝。</summary>
    private static readonly (UpdateStatus Status, bool IsAutomatic)[] EveryUpdateStatus =
        [.. Enum.GetValues<UpdateStatus>().Select(s => (s, true)), (UpdateStatus.Ready, false)];

    [Theory]
    [MemberData(nameof(EveryLanguage))]
    public void Every_update_status_fits(string language) => Ui.Run(() =>
    {
        Prepare(language);
        Assert.Equal(11, EveryUpdateStatus.Length);
        using (var screen = new SettingsScreen(_files, width: 720, height: 520))
        {
            var root = (FrameworkElement)screen.Window.Content;
            var general = screen.General();
            var automatic = (ToggleButton)general.FindName("AutoUpdateSwitch");
            var shown = new List<string>();
            foreach (var (status, isAutomatic) in EveryUpdateStatus)
            {
                automatic.IsChecked = isAutomatic;
                new UpdateState
                {
                    Status = status, Manifest = new UpdateManifest("1.10.12", 2_000_000, new string('a', 64), "AAAA"), Percent = 100,
                    LastChecked = new DateTimeOffset(new DateTime(2026, 12, 27, 22, 58, 0, DateTimeKind.Local)),
                }.Write(_files.UpdateState!);
                general.Refresh();
                foreach (var (width, height) in new[] { (720, 520), (900, 640) })
                {
                    (screen.Window.Width, screen.Window.Height) = (width, height);
                    Ui.Settle();
                    SettingsScreen.All<ScrollViewer>(general).First().ScrollToEnd();
                    Ui.Settle();
                    _case = $"{language}-{width}x{height}";
                    Check($"update-{status}{(isAutomatic ? "" : "-off")}", root);
                    // 整列都捲得到，上面的檢查才看得到它。
                    var row = (Border)general.FindName("VersionRow");
                    Assert.Equal(row.ActualHeight, Shown(row, root).Height, 0.6);
                }
                shown.Add(((TextBlock)general.FindName("StatusText")).Text);
            }
            // 有新版，以及已下載而開關關著，是同一句。
            Assert.Equal(10, shown.Distinct().Count());
        }
        AssertNoProblems();
    });

    // 選到「跟隨系統」時選單最寬，左邊的說明最擠。
    [Theory]
    [MemberData(nameof(EveryLanguage))]
    public void General_page_fits_when_the_language_follows_windows(string language)
    {
        System.Globalization.CultureInfo.CurrentUICulture = System.Globalization.CultureInfo.GetCultureInfo(language);
        Ui.Run(() =>
        {
            Prepare("system");
            _case = $"system-{language}-720x520";
            using (var screen = new SettingsScreen(_files, width: 720, height: 520))
            {
                Assert.Equal(Languages.All.Single(l => Languages.ValueOf(l.Choice) == language).Texts.SettingsTitle, screen.Window.Title);
                var choices = (ComboBox)screen.General().FindName("LanguageBox");
                Assert.Equal((0, Texts.Current.UseSystemSetting), (choices.SelectedIndex, choices.Text));
                Check("general", (FrameworkElement)screen.Window.Content);
            }
            AssertNoProblems();
        });
    }

    // 不放進視窗，搜尋框才不會拿到焦點；大小是視窗最小時裡面的空間。
    [Theory]
    [MemberData(nameof(EveryLanguage))]
    public void Picker_fits_in_the_smallest_window(string language) => Ui.Run(() =>
    {
        Prepare(language);
        Texts.Reload();
        var group = new PopGroup("some", "Chat", [.. Enumerable.Range(1, 10).Select(i => new PopItem($"App {i}", $"id.App {i}", null))]);
        var picker = new AppPicker(group, new LiveTexts());
        var host = new Border { Width = 700, Height = 480, Child = picker, Background = Brushes.White };
        host.Resources.MergedDictionaries.Add(new ResourceDictionary
        {
            Source = new Uri("pack://application:,,,/PresentationFramework.Fluent;component/Themes/Fluent.Light.xaml"),
        });
        System.Windows.Documents.TextElement.SetFontSize(host, 14);
        // 和視窗相同的字型。
        if (Languages.FontFor(Texts.Current) is { } font)
            System.Windows.Documents.TextElement.SetFontFamily(host, new FontFamily(font));
        TextOptions.SetTextFormattingMode(host, TextFormattingMode.Display);
        void Arrange()
        {
            host.Measure(new Size(host.Width, host.Height));
            host.Arrange(new Rect(0, 0, host.Width, host.Height));
        }

        Arrange();
        Check("picker-loading", host);
        var apps = new PickList([.. Enumerable.Range(9, 30).Select(i => new PopItem($"App {i}", $"id.App {i}", null))], group, new AppIcons(new StaThread("測試")));
        picker.Show(apps);
        var rows = apps.Search("");
        rows[2].IsChecked = true;
        Arrange();
        Ui.Settle();
        Check("picker", host);
        rows[3].IsChecked = true;
        Ui.Settle();
        Check("picker-full", host);

        ((TextBox)picker.FindName("SearchBox")).Text = "zzz";
        Ui.Settle();
        Check("picker-nothing", host);

        AssertNoProblems();
    });

    /// <summary>每個類別都有，其中一個放滿 12 個，一個只有 1 個。</summary>
    private static readonly PopItem[] ManyApps =
    [
        .. new[]
        {
            "Firefox", "Vivaldi", "Brave", "Opera", "Arc", "Zen", "LibreWolf", "Chromium", "Opera GX", "Tor Browser", "Google Chrome",
            "Microsoft Edge", "LINE", "Discord", "Notion", "Spotify", "OBS Studio", "Steam", "Epic Games Launcher", "Notepad++",
            "Visual Studio Code", "Claude", "Figma",
        }.Select(name => new PopItem(name, $"id.{name}", null)),
    ];

    public static TheoryData<string, string> EveryLanguageInBothThemes
    {
        get
        {
            var all = new TheoryData<string, string>();
            foreach (var (choice, _) in Languages.All)
            {
                all.Add(Languages.ValueOf(choice), "light");
                all.Add(Languages.ValueOf(choice), "dark");
            }
            return all;
        }
    }

    [Theory]
    [MemberData(nameof(EveryLanguageInBothThemes))]
    public void Welcome_page_fits_in_every_step(string language, string theme) => Ui.Run(() =>
    {
        _dark = theme == "dark";
        File.WriteAllText(_files.Settings, $$"""{ "language": "{{language}}", "theme": "{{theme}}" }""");

        void Walk(IReadOnlyList<PopItem> installed, FakePin taskbar, Action<SettingsScreen, WelcomePage, Action<string>> test)
        {
            File.Delete(_files.Groups);
            using var ready = new ManualResetEventSlim();
            using var screen = new SettingsScreen(
                _files, startBackground: () => { }, taskbar: taskbar, findPin: id => id == "browser" ? PinState.Pinned : PinState.NotPinned,
                installed: () =>
                {
                    ready.Wait(TimeSpan.FromSeconds(60));
                    return installed;
                });
            // 只看歡迎畫面，後面的頁面被它蓋住；圖要存整個視窗。
            void CheckSizes(string name)
            {
                foreach (var (width, height) in new[] { (720, 520), (900, 640) })
                {
                    (screen.Window.Width, screen.Window.Height) = (width, height);
                    Ui.Settle();
                    Assert.Equal((width, height), (screen.Window.ActualWidth, screen.Window.ActualHeight));
                    _case = $"{language}-{theme}-{width}x{height}";
                    Check(name, screen.Welcome!, (FrameworkElement)screen.Window.Content);
                }
            }

            var next = (Button)screen.Welcome!.FindName("NextButton");
            if (installed.Count == 0)
                CheckSizes("welcome-1-loading");
            Assert.False(next.IsEnabled);
            ready.Set();
            Ui.Until(() => next.IsEnabled, "列出 App");
            test(screen, screen.Welcome!, CheckSizes);
        }

        Walk([], new FakePin(), (_, _, check) => check("welcome-1-nothing"));
        Walk(ManyApps, new FakePin(), (screen, page, check) =>
        {
            screen.Window.UpdateLayout();
            Ui.Until(() => SettingsScreen.All<IconImage>(page).All(i => i.Source is not null), "圖示");
            Assert.Equal(ManyApps.Length, SettingsScreen.All<IconImage>(page).Count());
            check("welcome-1");
            page.ShowProblem(Texts.Current.NotSaved(Texts.Current.FileInUse));
            check("welcome-1-problem");

            SettingsScreen.Click((Button)page.FindName("NextButton"));
            var groups = (ItemsControl)page.FindName("GroupList");
            Ui.Until(() => groups.Items.Cast<WelcomeGroup>().All(g => g.Stage != PinStage.Checking), "查釘選狀態");
            screen.Window.UpdateLayout();
            // 視窗不在前景，所以會一直等。
            SettingsScreen.Click(SettingsScreen.All<Button>(groups).First(b => b is { Name: "Put", IsEnabled: true }));
            Assert.Equal([PinStage.Pinned, PinStage.Waiting, PinStage.NotPinned], groups.Items.Cast<WelcomeGroup>().Take(3).Select(g => g.Stage));
            check("welcome-2");
            page.ShowProblem(new[] { Texts.Current.NotPinned("Chat"), Texts.Current.NotAnsweredYet }.MaxBy(t => t.Length)!);
            check("welcome-2-problem");
            page.ShowProblem(Texts.Current.NotPinnedOpenFolder("Chat"), offersFolder: true);
            check("welcome-2-problem-folder");

            SettingsScreen.Click((Button)page.FindName("NextButton"));
            // 測試有設定 TASKBARPOP_HOME，所以開關不能按；存圖時看平常的樣子。
            var autoStart = (ToggleButton)page.FindName("AutoStartSwitch");
            (autoStart.IsEnabled, autoStart.IsChecked) = (true, true);
            check("welcome-3");
        });
        Walk(ManyApps, new FakePin { IsSupported = false }, (_, page, check) =>
        {
            SettingsScreen.Click((Button)page.FindName("NextButton"));
            check("welcome-2-folder");
        });
        AssertNoProblems();
    });

    [Fact]
    public void A_word_that_does_not_fit_is_found() => Ui.Run(() =>
    {
        const string Word = "Verknüpfungseinstellungen";
        string? Cut(string text, double width)
        {
            var block = new TextBlock { Text = text, TextWrapping = TextWrapping.Wrap };
            var host = new Border { Width = width, Child = block };
            host.Measure(new Size(width, 1000));
            host.Arrange(new Rect(host.DesiredSize));
            return CutBy(block, host);
        }

        Assert.StartsWith("最長的字「Verknüpfungseinstellungen」需要 ", Cut($"Die {Word} öffnen", 80));
        Assert.StartsWith("最長的字「Verknüpfungseinstellungen」需要 ", Cut($"設定{Word}設定", 80));
        Assert.Null(Cut($"Die {Word} öffnen", 300));
        // 中日韓文字本來就可以在任何兩個字之間換行。
        Assert.Null(Cut("變更會立即生效，下方提示的按鈕也會換成新的語言", 80));
        Assert.Null(Cut("작업표시줄에고정하면사용할수있습니다", 80));
    });

    /* ---------- 檢查 ---------- */

    private void AssertNoProblems() => Assert.Equal("", string.Join("\n", _problems));

    private void Check(string name, FrameworkElement root, FrameworkElement? picture = null)
    {
        root.UpdateLayout();
        Ui.Settle();
        var texts = SettingsScreen.All<TextBlock>(root).Where(t => t is not Glyph && t.IsVisibleIn(root) && t.Text.Length > 0 && !IsInPreview(t) && !Ancestors(t, root).Any(a => a is ScrollBar)).ToList();
        Assert.NotEmpty(texts);
        foreach (var text in texts)
        {
            if (CutBy(text, root) is { } how)
                _problems.Add($"{_case} {name}：「{text.Text}」{how}");
        }

        // 卡片與面板的外框也要完整。
        foreach (var card in SettingsScreen.All<Border>(root).Where(b => b.CornerRadius.TopLeft >= 6 && b.IsVisibleIn(root) && !IsInPreview(b)))
        {
            if (ClippedBy(card, root) is { } how)
                _problems.Add($"{_case} {name}：{card.RenderSize} 的外框 {card.Name} {how}");
        }

        // 只看最外層的控制項：選單裡的按鈕本來就在選單上面。
        var controls = SettingsScreen.All<Control>(root)
            .Where(c => c is ButtonBase or TextBox or ComboBox && c.IsVisibleIn(root) && !Ancestors(c, root).Any(a => a is ButtonBase or TextBox or ComboBox or ScrollBar))
            .Where(c => c is not ScrollBar && !IsInPreview(c))
            .ToList();
        Assert.NotEmpty(controls);
        var boxes = controls.Select(c => (What: $"{c.GetType().Name} {c.Name}", Element: (FrameworkElement)c))
            .Concat(texts.Where(t => t.IsHitTestVisible && !Ancestors(t, root).Any(controls.Contains)).Select(t => (What: $"「{t.Text}」", Element: (FrameworkElement)t)))
            .Select(b => (b.What, Bounds: Shown(b.Element, root)))
            .Where(b => !b.Bounds.IsEmpty)
            .ToList();
        for (var i = 0; i < boxes.Count; i++)
        {
            for (var j = i + 1; j < boxes.Count; j++)
            {
                var both = Rect.Intersect(boxes[i].Bounds, boxes[j].Bounds);
                if (!both.IsEmpty && both.Width > 0.5 && both.Height > 0.5)
                    _problems.Add($"{_case} {name}：{boxes[i].What} 和 {boxes[j].What} 重疊 {both}");
            }
        }
        Save(name, picture ?? root);
    }

    private static bool IsInPreview(DependencyObject element) => Ancestors(element, null).Any(a => a is PreviewStage);

    private static IEnumerable<DependencyObject> Ancestors(DependencyObject element, DependencyObject? root)
    {
        for (var at = VisualTreeHelper.GetParent(element); at is not null && at != root; at = VisualTreeHelper.GetParent(at))
            yield return at;
    }

    /// <summary>沒有被切掉時回 null。</summary>
    private static string? CutBy(TextBlock text, FrameworkElement root)
    {
        // 使用者自己的名稱太長時本來就用省略號，測試用的都很短。
        var needed = Needed(text, text.TextWrapping == TextWrapping.NoWrap ? double.PositiveInfinity : text.ActualWidth);
        if (needed.Width > text.ActualWidth + 0.5 || needed.Height > text.ActualHeight + 0.5)
            return $"需要 {needed}，只有 {text.ActualWidth:0.#},{text.ActualHeight:0.#}";
        // 自動換行時，太長的單字會從中間斷開。
        if (text.TextWrapping != TextWrapping.NoWrap)
        {
            var (word, width) = EastAsian().Replace(text.Text, " ").Split(' ')
                .Select(w => (Word: w, Needed(text, double.PositiveInfinity, w).Width)).MaxBy(w => w.Width);
            if (width > text.ActualWidth + 0.5)
                return $"最長的字「{word}」需要 {width:0.#}，只有 {text.ActualWidth:0.#}";
        }
        return ClippedBy(text, root);
    }

    /// <summary>被外層切掉或超出畫面；沒有時回 null。</summary>
    private static string? ClippedBy(FrameworkElement element, FrameworkElement root)
    {
        var bounds = new Rect(element.RenderSize);
        for (var at = element; ; at = NextUp(at))
        {
            var inside = element.TransformToAncestorOrSelf(at).TransformBounds(bounds);
            // 清單可以上下捲動，超出範圍不算切掉。
            if (at is ScrollContentPresenter)
                bounds = Rect.Intersect(bounds, element.TransformToAncestorOrSelf(at).Inverse.TransformBounds(new Rect(0, 0, 10000, at.ActualHeight)));
            else if (LayoutInformation.GetLayoutClip(at) is { } clip && !Contains(clip.Bounds, inside))
                return $"被 {at.GetType().Name} {at.Name} 切掉：{inside} 超出 {clip.Bounds}";
            if (bounds.IsEmpty)
                return null;
            if (at is ScrollContentPresenter && (inside.Left < -0.5 || inside.Right > at.ActualWidth + 0.5))
                return $"超出捲動範圍的寬度：{inside}";
            if (at == root)
                return Contains(new Rect(root.RenderSize), inside) ? null : $"超出畫面：{inside}";
        }
    }

    /// <summary>中日韓的文字與全形標點，可以在任何兩個字之間換行。</summary>
    [GeneratedRegex(@"[\u1100-\u11FF\u3000-\u9FFF\uAC00-\uD7AF\uF900-\uFAFF\uFF00-\uFFEF]")]
    private static partial Regex EastAsian();

    private static FrameworkElement NextUp(DependencyObject at)
    {
        do
            at = VisualTreeHelper.GetParent(at);
        while (at is not FrameworkElement);
        return (FrameworkElement)at;
    }

    private static bool Contains(Rect outer, Rect inner)
    {
        outer.Inflate(0.6, 0.6);
        return outer.Contains(inner);
    }

    /// <summary>同樣的字型與寬度，不受限制時需要多大。</summary>
    private static Size Needed(TextBlock text, double width, string? part = null)
    {
        var copy = new TextBlock
        {
            Text = part ?? text.Text,
            FontFamily = text.FontFamily,
            FontSize = text.FontSize,
            FontStretch = text.FontStretch,
            FontStyle = text.FontStyle,
            FontWeight = text.FontWeight,
            Language = text.Language,
            LineHeight = text.LineHeight,
            LineStackingStrategy = text.LineStackingStrategy,
            Padding = text.Padding,
            TextWrapping = double.IsInfinity(width) ? TextWrapping.NoWrap : text.TextWrapping,
        };
        TextOptions.SetTextFormattingMode(copy, TextOptions.GetTextFormattingMode(text));
        copy.Measure(new Size(width, double.PositiveInfinity));
        return copy.DesiredSize;
    }

    /// <summary>在畫面上真的看得到的範圍；捲到外面時是空的。</summary>
    private static Rect Shown(FrameworkElement element, FrameworkElement root)
    {
        var bounds = element.TransformToAncestor(root).TransformBounds(new Rect(element.RenderSize));
        foreach (var scroll in Ancestors(element, root).OfType<ScrollContentPresenter>())
            bounds = Rect.Intersect(bounds, scroll.TransformToAncestor(root).TransformBounds(new Rect(scroll.RenderSize)));
        return bounds;
    }

    private void Save(string name, FrameworkElement root)
    {
        if (Environment.GetEnvironmentVariable("TASKBARPOP_SCREENS") is not { Length: > 0 } folder)
            return;
        const double Scale = 2;
        var size = root.RenderSize;
        var drawing = new DrawingVisual();
        using (var context = drawing.RenderOpen())
        {
            // 視窗的底色由系統畫，這裡用相近的顏色。
            context.DrawRectangle(new SolidColorBrush(_dark ? Color.FromRgb(0x20, 0x20, 0x20) : Color.FromRgb(0xF3, 0xF3, 0xF3)), null, new Rect(size));
            // 沒有指定範圍時只會取有畫東西的部分，再拉大到整張圖。
            context.DrawRectangle(new VisualBrush(root) { Viewbox = new Rect(size), ViewboxUnits = BrushMappingMode.Absolute }, null, new Rect(size));
        }
        var image = new RenderTargetBitmap((int)(size.Width * Scale), (int)(size.Height * Scale), 96 * Scale, 96 * Scale, PixelFormats.Pbgra32);
        image.Render(drawing);
        var png = new PngBitmapEncoder { Frames = { BitmapFrame.Create(image) } };
        Directory.CreateDirectory(folder);
        using var file = File.Create(Path.Combine(folder, $"{_case}-{name}.png"));
        png.Save(file);
    }
}

file static class VisualExtensions
{
    /// <summary>IsVisible 要在視窗裡才是 true，沒放進視窗的面板也要能檢查。</summary>
    public static bool IsVisibleIn(this UIElement element, DependencyObject root)
    {
        for (DependencyObject? at = element; at is not null; at = VisualTreeHelper.GetParent(at))
        {
            if (at is UIElement { Visibility: not Visibility.Visible })
                return false;
            if (at == root)
                return true;
        }
        return false;
    }

    public static GeneralTransform TransformToAncestorOrSelf(this Visual visual, Visual ancestor) =>
        visual == ancestor ? Transform.Identity : visual.TransformToAncestor(ancestor);
}
