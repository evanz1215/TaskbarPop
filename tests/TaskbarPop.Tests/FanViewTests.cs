using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Automation.Provider;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using TaskbarPop.Core;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

public class FanViewTests
{
    private static readonly Color Accent = Color.FromRgb(0x00, 0x67, 0xC0);
    private static readonly Color DarkPlate = Color.FromRgb(0x2C, 0x2C, 0x2C);
    private static readonly Color LightPlate = Color.FromRgb(0xFB, 0xFB, 0xFB);

    private static readonly FanFrame Frame = FanFrame.Compute(3, PopAnchor.FromCursor(
        new Point(1000, 1400), new ScreenInfo(new Rect(0, 0, 2560, 1440), new Rect(0, 0, 2560, 1392), 1, 8.33)));

    /// <summary>三個項目：紅、白、紅。</summary>
    private static FanView Create(PopStyle style, bool light = false, PopFeel feel = PopFeel.Soft)
    {
        var group = new PopGroup("dev", "開發", [.. new[] { "甲", "乙", "丙" }.Select(n => new PopItem(n, n, null))]);
        PopIcon[] icons =
        [
            new(TestImages.Solid(Colors.Red), false),
            new(TestImages.Solid(Colors.White), true),
            new(TestImages.Solid(Colors.Red), false),
        ];
        var view = new FanView(group, icons, new PopSettings(style, feel), new PopTheme(light, Accent), Frame, animate: false);
        view.Measure(new Size(Frame.Width, Frame.Height));
        view.Arrange(new Rect(0, 0, Frame.Width, Frame.Height));
        view.UpdateLayout();
        return view;
    }

    private static BitmapSource Draw(FanView view)
    {
        var target = new RenderTargetBitmap(Frame.Pixels.Width, Frame.Pixels.Height, 96, 96, PixelFormats.Pbgra32);
        target.Render(view);
        return target;
    }

    /// <summary>第 index 個項目中心往右 dx、往下 dy 的顏色。</summary>
    private static Color ColorAt(BitmapSource image, int index, double dx, double dy) =>
        TestImages.At(image, (int)(Frame.Centers[index].X + dx), (int)(Frame.Centers[index].Y + dy));

    // 陰影效果合成時，顏色可能差 1。
    private static void AssertColor(Color expected, Color actual)
    {
        Assert.Equal(255, actual.A);
        Assert.InRange(actual.R, expected.R - 1, expected.R + 1);
        Assert.InRange(actual.G, expected.G - 1, expected.G + 1);
        Assert.InRange(actual.B, expected.B - 1, expected.B + 1);
    }

    [Fact]
    public void Circle_puts_a_plate_under_each_app() => Sta.Run(() =>
    {
        var image = Draw(Create(PopStyle.Circle));

        AssertColor(Colors.Red, ColorAt(image, 0, 14, 0));
        AssertColor(DarkPlate, ColorAt(image, 0, 0, 22));
        // 兩個圓中間只剩陰影，不是底板。
        var between = Frame.Centers[0] + (Frame.Centers[1] - Frame.Centers[0]) / 2;
        Assert.InRange(TestImages.At(image, (int)between.X, (int)between.Y).A, 1, 200);
    });

    [Fact]
    public void Fan_joins_all_apps_with_one_plate() => Sta.Run(() =>
    {
        var image = Draw(Create(PopStyle.Fan));

        AssertColor(Colors.Red, ColorAt(image, 0, 14, 0));
        AssertColor(DarkPlate, ColorAt(image, 0, 0, 22));
        // 弧的中線上、兩個項目的正中間。
        var arc = Frame.Arcs[0];
        var angle = (arc.StartAngle + 0) / 2;
        var x = arc.Center.X + arc.Radius * Math.Sin(angle);
        var y = arc.Center.Y - arc.Radius * Math.Cos(angle);
        AssertColor(DarkPlate, TestImages.At(image, (int)x, (int)y));
    });

    [Fact]
    public void Fan_keeps_the_ring_and_the_disc_inside_the_plate() => Sta.Run(() =>
    {
        var plain = Draw(Create(PopStyle.Fan, light: true));
        // 底板外緣在 28；白色圖示墊的深色圓和滑過的亮圓一樣大。
        AssertColor(DarkPlate, ColorAt(plain, 1, 0, 22));
        AssertColor(LightPlate, ColorAt(plain, 1, 0, 26));

        var view = Create(PopStyle.Fan);
        var before = Draw(view);
        view.Items[1].ShowRing = true;
        view.UpdateLayout();
        var after = Draw(view);
        Assert.NotEqual(ColorAt(before, 1, 0, 25), ColorAt(after, 1, 0, 25));
        for (var dy = 28; dy <= 40; dy++)
        {
            Assert.Equal(ColorAt(before, 1, 0, dy), ColorAt(after, 1, 0, dy));
            Assert.Equal(ColorAt(before, 1, 0, -dy), ColorAt(after, 1, 0, -dy));
        }
    });

    [Fact]
    public void Bare_has_bigger_icons_and_no_plate() => Sta.Run(() =>
    {
        var image = Draw(Create(PopStyle.Bare));

        // 32 的圖示到不了 19，42 的可以。
        AssertColor(Colors.Red, ColorAt(image, 0, 19, 0));
        Assert.InRange(ColorAt(image, 0, -27, 0).A, 0, 100);
    });

    [Theory]
    [InlineData("Circle")]
    [InlineData("Fan")]
    public void In_light_mode_only_the_white_icon_gets_a_dark_disc(string style) => Sta.Run(() =>
    {
        var image = Draw(Create(Enum.Parse<PopStyle>(style), light: true));

        AssertColor(LightPlate, ColorAt(image, 0, 0, 22));
        AssertColor(DarkPlate, ColorAt(image, 1, 0, 22));
        AssertColor(Colors.White, ColorAt(image, 1, 0, 0));
        AssertColor(LightPlate, ColorAt(image, 2, 0, 22));
    });

    /// <summary>小點中心在項目中心下方多遠。</summary>
    private static int DotOffset(PopStyle style) => style == PopStyle.Bare ? 26 : 21;

    /// <summary>顏色不同的像素，座標相對於第 index 個項目的中心。</summary>
    private static List<(int X, int Y)> Changed(BitmapSource before, BitmapSource after, int index)
    {
        var (a, b) = (TestImages.Pixels(before), TestImages.Pixels(after));
        var center = Frame.Centers[index];
        return [.. Enumerable.Range(0, a.Length / 4)
            .Where(i => !a.AsSpan(i * 4, 4).SequenceEqual(b.AsSpan(i * 4, 4)))
            .Select(i => (i % before.PixelWidth - (int)center.X, i / before.PixelWidth - (int)center.Y))];
    }

    [Theory]
    [InlineData("Circle", false)]
    [InlineData("Circle", true)]
    [InlineData("Fan", false)]
    [InlineData("Fan", true)]
    [InlineData("Bare", false)]
    [InlineData("Bare", true)]
    public void Running_apps_get_an_accent_dot_and_the_others_do_not_change(string style, bool light) => Sta.Run(() =>
    {
        var view = Create(Enum.Parse<PopStyle>(style), light);
        var offset = DotOffset(Enum.Parse<PopStyle>(style));
        var before = Draw(view);

        // 0 是紅色圖示，1 是白色圖示，淺色時墊的底不同。
        for (var i = 0; i < 2; i++)
        {
            view.Items[i].IsRunning = true;
            view.UpdateLayout();
            var after = Draw(view);

            AssertColor(Accent, ColorAt(after, i, 0, offset));
            // 直徑 4 的圓，整張圖只有這 16 個像素會變，其他項目與圖示都不受影響。
            var dot = from y in Enumerable.Range(offset - 2, 4) from x in Enumerable.Range(-2, 4) select (x, y);
            Assert.Equal(dot, Changed(before, after, i));

            view.Items[i].IsRunning = false;
            view.UpdateLayout();
            Assert.Empty(Changed(before, Draw(view), i));
        }
    });

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void Fan_keeps_the_dots_inside_the_plate(bool light) => Sta.Run(() =>
    {
        var view = Create(PopStyle.Fan, light);
        var before = Draw(view);
        for (var i = 0; i < 3; i++)
        {
            view.Items[i].IsRunning = true;
            view.UpdateLayout();
            var changed = Changed(before, Draw(view), i);

            Assert.Equal(16, changed.Count);
            // 畫小點之前，那裡全部是底板的顏色；白色圖示在淺色模式墊的是深色圓。
            Assert.All(changed, p => AssertColor(light && i != 1 ? LightPlate : DarkPlate, ColorAt(before, i, p.X, p.Y)));

            view.Items[i].IsRunning = false;
            view.UpdateLayout();
        }
    });

    private static string[] Statuses(FanView view) => [.. view.Items.Select(i => new ButtonAutomationPeer(i).GetItemStatus())];

    [Fact]
    public void Assistive_tools_can_tell_which_apps_are_running() => Sta.Run(() =>
    {
        var view = Create(PopStyle.Circle);
        Assert.Equal(["", "", ""], Statuses(view));

        view.Items[1].IsRunning = true;
        Assert.Equal(["", "執行中", ""], Statuses(view));

        view.Items[1].IsRunning = false;
        Assert.Equal(["", "", ""], Statuses(view));
    });

    /// <summary>換語言的測試不能和其他測試同時跑，所以自成一個類別。</summary>
    [Collection(TestLanguage.Collection)]
    public class InEnglish
    {
        [Fact]
        public void Assistive_tools_can_tell_which_apps_are_running()
        {
            using var language = new TestLanguage(LanguageChoice.En);
            Sta.Run(() =>
            {
                var view = Create(PopStyle.Circle);
                view.Items[1].IsRunning = true;

                Assert.Equal(["", "Running", ""], Statuses(view));
            });
        }
    }

    /// <summary>滑鼠移到項目上或離開；IsMouseOver 由真的滑鼠決定，測試改不了。</summary>
    internal static void Mouse(FanItem item, bool enter) => item.RaiseEvent(new MouseEventArgs(InputManager.Current.PrimaryMouseDevice, 0)
    {
        RoutedEvent = enter ? UIElement.MouseEnterEvent : UIElement.MouseLeaveEvent,
    });

    /// <summary>正在顯示的名稱與停留提示，名稱在前。</summary>
    internal static List<Border> Tags(FanView view) =>
        [.. view.Children.OfType<Border>().Where(t => t.Visibility == Visibility.Visible)];

    internal static TextBlock TextOf(Border tag) => (TextBlock)tag.Child;

    internal static string[] TagTexts(FanView view) => [.. Tags(view).Select(t => TextOf(t).Text)];

    /// <summary>停留提示的位置與大小，每種語言用各自的字型。換語言的測試自成一個類別。</summary>
    [Collection(TestLanguage.Collection)]
    public class Hint
    {
        private const string LongName = "Visual Studio Code Insiders (64-bit)";

        private static FanView CreateRow(int count, FanFrame frame, FakeClock clock, bool light = false)
        {
            var group = new PopGroup("dev", "開發",
                [.. Enumerable.Range(0, count).Select(i => new PopItem(i == 0 ? LongName : $"App {i}", $"{i}", null))]);
            var icons = Enumerable.Repeat(new PopIcon(TestImages.Solid(Colors.Red), false), count).ToList();
            var view = new FanView(group, icons, new PopSettings(PopStyle.Circle, PopFeel.Soft, WhenRunning: RunningChoice.Switch),
                new PopTheme(light, Accent), frame, animate: false, clock);
            foreach (var item in view.Items)
                item.IsRunning = true;
            Layout(view, frame);
            return view;
        }

        private static void Layout(FanView view, FanFrame frame)
        {
            view.Measure(new Size(frame.Width, frame.Height));
            view.Arrange(new Rect(0, 0, frame.Width, frame.Height));
            view.UpdateLayout();
        }

        private static FanFrame FrameFor(int count, double iconX, double taskbar = 48, double scale = 1) =>
            FanFrame.Compute(count, PopAnchor.FromCursor(new Point(iconX, 1430), new ScreenInfo(
                new Rect(0, 0, 2560, 1440), new Rect(0, 0, 2560, 1440 - taskbar * scale), scale, 8.33)));

        /// <summary>停在第 index 個項目上半秒。</summary>
        private static void Rest(FanView view, FanFrame frame, FakeClock clock, int index)
        {
            Mouse(view.Items[index], enter: true);
            clock.Advance(TimeSpan.FromSeconds(0.5));
            Layout(view, frame);
        }

        private static Rect Area(FanView view, FrameworkElement element) =>
            element.TransformToAncestor(view).TransformBounds(new Rect(element.RenderSize));

        /// <summary>不受限制時，這句話需要多寬。</summary>
        private static double WidthOf(TextBlock text)
        {
            var copy = new TextBlock { Text = text.Text, FontFamily = text.FontFamily, FontSize = text.FontSize };
            copy.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
            return copy.DesiredSize.Width;
        }

        /// <summary>提示在視窗裡、沒有截斷，也不碰到任何項目與名稱。</summary>
        private static void AssertClear(FanView view, FanFrame frame)
        {
            var (name, hint) = (Area(view, Tags(view)[0]), Area(view, Tags(view)[1]));
            var text = TextOf(Tags(view)[1]);
            const double rounding = 0.001;
            Assert.Equal(19, hint.Height, rounding);
            Assert.InRange(hint.Left, -rounding, frame.Width);
            Assert.InRange(hint.Right, 0, frame.Width + rounding);
            Assert.Equal(0, hint.Top, rounding);
            Assert.True(text.ActualWidth >= WidthOf(text) - rounding, $"{text.Text} 要 {WidthOf(text)}，只有 {text.ActualWidth}");
            Assert.True(name.Top >= hint.Bottom + 1, $"{text.Text} 的下緣 {hint.Bottom}，名稱的上緣 {name.Top}");
            // 圓形底滑過時有 2 的邊。
            Assert.All(frame.Centers, c => Assert.True(c.Y - 31 > hint.Bottom));
        }

        public static TheoryData<int, double, double> Rows()
        {
            var data = new TheoryData<int, double, double>();
            foreach (var count in new[] { 1, 3, 5, 6, 8, 12 })
            foreach (var taskbar in new[] { 32, 48 })
            foreach (var scale in new[] { 1, 1.5 })
                data.Add(count, taskbar, scale);
            return data;
        }

        [Theory]
        [MemberData(nameof(Rows))]
        public void Fits_above_the_group_in_every_language(int count, double taskbar, double scale)
        {
            var frame = FrameFor(count, 1280, taskbar, scale);
            var highest = frame.Centers.ToList().FindIndex(c => c.Y == frame.Centers.Min(p => p.Y));
            foreach (var (choice, texts) in Languages.All)
            {
                using var language = new TestLanguage(choice);
                Ui.Run(() =>
                {
                    var clock = new FakeClock();
                    var view = CreateRow(count, frame, clock);
                    foreach (var index in new[] { 0, highest, count - 1 })
                    {
                        Rest(view, frame, clock, index);

                        Assert.Equal([view.Items[index].Item.Name, texts.OpenNewWindowHint], TagTexts(view));
                        AssertClear(view, frame);
                        var hint = Area(view, Tags(view)[1]);
                        Assert.Equal((frame.Centers.Min(c => c.X) + frame.Centers.Max(c => c.X)) / 2, (hint.Left + hint.Right) / 2, 1.0);
                        Assert.Equal(
                            Languages.FontFor(texts) ?? SystemFonts.MessageFontFamily.Source, TextOf(Tags(view)[1]).FontFamily.Source);
                        if (index == 0 && (taskbar, scale) == (48, 1))
                            Save($"hint-{count}-{Languages.ValueOf(choice)}", view, frame);

                        Mouse(view.Items[index], enter: false);
                        Assert.Empty(TagTexts(view));
                    }
                });
            }
        }

        [Theory]
        [InlineData(24)]
        [InlineData(2536)]
        public void Near_an_edge_only_the_hints_that_fit_are_shown(double iconX)
        {
            var shown = new List<string>();
            foreach (var count in new[] { 1, 5 })
            {
                var frame = FrameFor(count, iconX);
                foreach (var (choice, texts) in Languages.All)
                {
                    using var language = new TestLanguage(choice);
                    Ui.Run(() =>
                    {
                        var clock = new FakeClock();
                        var view = CreateRow(count, frame, clock);
                        Rest(view, frame, clock, 0);

                        Assert.Equal(LongName, TagTexts(view)[0]);
                        if (Tags(view).Count == 1)
                            return;
                        AssertClear(view, frame);
                        shown.Add($"{count} {Languages.ValueOf(choice)}");
                    });
                }
            }

            // 一個項目時視窗只剩 140 寬；五個項目時每種語言都放得下。
            Assert.DoesNotContain("1 de", shown);
            Assert.Equal(Languages.All.Select(l => $"5 {Languages.ValueOf(l.Choice)}"), shown.Where(s => s[0] == '5'));
        }

        [Fact]
        public void Does_not_block_the_mouse() => Ui.Run(() =>
        {
            var (frame, clock) = (FrameFor(1, 1280), new FakeClock());
            var view = CreateRow(1, frame, clock);
            Rest(view, frame, clock, 0);
            var hint = Area(view, Tags(view)[1]);

            Assert.Null(view.InputHitTest(new Point(hint.Left + hint.Width / 2, hint.Top + hint.Height / 2)));
        });

        /// <summary>環境變數 TASKBARPOP_SCREENS 是資料夾時，順便存成圖給人看。</summary>
        private static void Save(string name, FanView view, FanFrame frame)
        {
            if (Environment.GetEnvironmentVariable("TASKBARPOP_SCREENS") is not { Length: > 0 } folder)
                return;
            const int Scale = 2;
            var area = new Rect(0, 0, frame.Width, frame.Height);
            var drawing = new DrawingVisual();
            using (var context = drawing.RenderOpen())
            {
                // 展開的視窗是透明的，墊一個接近桌面的顏色才看得清楚。
                context.DrawRectangle(new SolidColorBrush(Color.FromRgb(0x2F, 0x7F, 0xC9)), null, area);
                context.DrawRectangle(new VisualBrush(view) { Viewbox = area, ViewboxUnits = BrushMappingMode.Absolute }, null, area);
            }
            var image = new RenderTargetBitmap(
                (int)(frame.Width * Scale), (int)(frame.Height * Scale), 96 * Scale, 96 * Scale, PixelFormats.Pbgra32);
            image.Render(drawing);
            Directory.CreateDirectory(folder);
            using var file = File.Create(Path.Combine(folder, $"{name}.png"));
            new PngBitmapEncoder { Frames = { BitmapFrame.Create(image) } }.Save(file);
        }
    }

    [Fact]
    public void Buttons_carry_the_configured_names_in_order() => Sta.Run(() =>
        Assert.Equal(["甲", "乙", "丙"], Create(PopStyle.Circle).Items.Select(AutomationProperties.GetName)));

    [Theory]
    [InlineData("Circle", 0.35)]
    [InlineData("Fan", 0)]
    [InlineData("Bare", 0.35)]
    public void Opening_starts_at_the_taskbar_icon(string style, double scale) => Sta.Run(() =>
    {
        var view = Create(Enum.Parse<PopStyle>(style));

        view.PoseOpening(0);

        for (var i = 0; i < 3; i++)
        {
            var center = view.Items[i].Pose.Transform(new Point(29, 29)) - new Point(29, 29) + Frame.Centers[i];
            Assert.Equal(Frame.Icon.X, center.X, 0.001);
            Assert.Equal(Frame.Icon.Y, center.Y, 0.001);
            Assert.Equal(scale, view.Items[i].Pose.M11, 0.001);
            Assert.Equal(0.0, view.Items[i].Opacity);
        }
    });

    [Theory]
    [InlineData("Circle")]
    [InlineData("Fan")]
    [InlineData("Bare")]
    public void Closing_halfway_continues_from_the_current_pose_and_ends_at_the_icon(string style) => Sta.Run(() =>
    {
        var view = Create(Enum.Parse<PopStyle>(style));
        view.PoseOpening(0.09);
        var before = view.Items.Select(i => i.Pose).ToList();
        var plate = view.PlatePose;
        Assert.NotEqual(Matrix.Identity, before[0]);

        view.BeginClosing();
        view.PoseClosing(0);

        Assert.Equal(before, view.Items.Select(i => i.Pose));
        Assert.Equal(plate, view.PlatePose);

        view.PoseClosing(PopSpring.CloseSeconds);
        var end = view.Items[0].Pose.Transform(new Point(29, 29)) - new Point(29, 29) + Frame.Centers[0];
        Assert.Equal(Frame.Icon.X, end.X, 0.001);
        Assert.Equal(Frame.Icon.Y, end.Y, 0.001);
        Assert.Equal(0.0, view.Items[0].Opacity);
    });

    [Theory]
    [InlineData("Circle")]
    [InlineData("Fan")]
    [InlineData("Bare")]
    public void Nudging_changes_the_view_without_a_visible_difference(string style) => Sta.Run(() =>
    {
        var view = Create(Enum.Parse<PopStyle>(style));
        var before = TestImages.Pixels(Draw(view));

        view.Nudge();
        Assert.Equal(0.999, view.Opacity);
        var after = TestImages.Pixels(Draw(view));
        Assert.All(Enumerable.Range(0, before.Length).Where(i => i % 4 == 3), i => Assert.InRange(after[i], before[i] - 1, before[i] + 1));

        view.Nudge();
        Assert.Equal(1.0, view.Opacity);
        view.Nudge();
        view.EndNudging();
        Assert.Equal(1.0, view.Opacity);
    });

    [Theory]
    [InlineData("Circle")]
    [InlineData("Fan")]
    [InlineData("Bare")]
    public void Before_opening_one_faint_dot_stays_in_the_window(string style) => Sta.Run(() =>
    {
        var view = Create(Enum.Parse<PopStyle>(style));
        view.PoseOpening(0);

        var pixels = TestImages.Pixels(Draw(view));

        var alphas = Enumerable.Range(0, pixels.Length).Where(i => i % 4 == 3 && pixels[i] > 0).Select(i => (int)pixels[i]);
        Assert.InRange(alphas.Count(), 1, 4);
        Assert.Equal(1, alphas.Max());
    });

    [Fact]
    public void Fan_plate_grows_out_of_the_icon() => Sta.Run(() =>
    {
        var view = Create(PopStyle.Fan);

        view.PoseOpening(0.1);

        Assert.Equal(0.5976, view.PlatePose.M11, 0.0001);
        Assert.Equal(Frame.Icon.X, view.PlatePose.Transform(Frame.Icon).X, 0.001);
        Assert.Equal(Frame.Icon.Y, view.PlatePose.Transform(Frame.Icon).Y, 0.001);
    });

    [Theory]
    [InlineData("Smooth", 0.50675, 0.70)]
    [InlineData("Soft", 0.59762, 0.62)]
    [InlineData("Bouncy", 0.70134, 0.95)]
    public void Opening_follows_the_chosen_feel(string feel, double atTenth, double seconds) => Sta.Run(() =>
    {
        var view = Create(PopStyle.Fan, feel: Enum.Parse<PopFeel>(feel));
        Assert.Equal(Matrix.Identity, view.PlatePose);

        view.PoseOpening(0.1);
        Assert.Equal(atTenth, view.PlatePose.M11, 0.0001);
        Assert.Equal(atTenth, view.Items[0].Pose.M11, 0.0001);

        view.PoseOpening(seconds - 0.001);
        Assert.NotEqual(Matrix.Identity, view.PlatePose);
        view.Settle();
        Assert.Equal(Matrix.Identity, view.PlatePose);
        Assert.Equal(Matrix.Identity, view.Items[0].Pose);
    });

    [Fact]
    public void Only_the_round_area_of_an_app_counts_as_inside() => Sta.Run(() =>
    {
        var view = Create(PopStyle.Fan);

        Assert.True(view.IsOverItem(Frame.Centers[1] + new Vector(28, 0)));
        Assert.False(view.IsOverItem(Frame.Centers[1] + new Vector(0, 31)));
        Assert.False(view.IsOverItem(Frame.Centers[1] + new Vector(25, -25)));
    });

    [Fact]
    public void Menu_lists_the_styles_and_settings_and_reports_the_choice() => Sta.Run(() =>
    {
        var chosen = new List<PopStyle>();
        var settings = 0;
        var menu = PopMenu.Create(PopStyle.Fan, new PopTheme(false, Accent), chosen.Add, () => settings++);
        var items = menu.Items.OfType<MenuItem>().ToList();

        Assert.Equal(["圓形底", "扇形底板", "只有圖示", "設定…"], items.Select(i => (string)i.Header));
        Assert.Equal([false, true, false, false], items.Select(i => i.IsChecked));
        Assert.Equal([3], Enumerable.Range(0, menu.Items.Count).Where(i => menu.Items[i] is Separator));

        items[2].IsChecked = true;
        Assert.Equal([PopStyle.Bare], chosen);
        Assert.Equal(0, settings);

        items[3].RaiseEvent(new RoutedEventArgs(MenuItem.ClickEvent));
        Assert.Equal([PopStyle.Bare], chosen);
        Assert.Equal(1, settings);
    });

    [Fact]
    public void Assistive_tools_can_read_the_keys_for_a_new_window() => Sta.Run(() =>
    {
        var menu = PopMenu.Create(PopStyle.Fan, new PopTheme(false, Accent), _ => { }, () => { });
        menu.OfferNewWindow(() => { });

        var peers = menu.Items.OfType<MenuItem>().Select(i => new MenuItemAutomationPeer(i)).ToList();
        Assert.Equal(["開新視窗", "圓形底", "扇形底板", "只有圖示", "設定…"], peers.Select(p => p.GetName()));
        Assert.Equal(["Shift + 點選", "", "", "", ""], peers.Select(p => p.GetAcceleratorKey()));
    });

    [Fact]
    public void Commands_without_keys_take_no_extra_room() => Sta.Run(() =>
    {
        var menu = PopMenu.Create(PopStyle.Fan, new PopTheme(false, Accent), _ => { }, () => { });
        menu.Measure(new Size(1000, 1000));
        menu.Arrange(new Rect(menu.DesiredSize));
        var before = menu.DesiredSize;

        foreach (var item in menu.Items.OfType<MenuItem>())
        {
            // 左右留白 30、打勾的欄位 22、上下留白 12。
            var text = SettingsScreen.All<ContentPresenter>(item).Single().DesiredSize;
            Assert.Equal(text.Width + 52, item.DesiredSize.Width, 0.01);
            Assert.Equal(text.Height + 12, item.DesiredSize.Height, 0.01);
        }

        menu.OfferNewWindow(() => { });
        menu.UpdateLayout();
        Assert.True(menu.DesiredSize.Width > before.Width);
        menu.OfferNewWindow(null);
        menu.UpdateLayout();
        Assert.Equal(before, menu.DesiredSize);
    });

    [Fact]
    public void Clicking_the_current_style_keeps_its_check_and_reports_nothing() => Sta.Run(() =>
        AssertCurrentStyleStays(peer => ((IInvokeProvider)peer.GetPattern(PatternInterface.Invoke)).Invoke()));

    [Fact]
    public void Toggling_the_current_style_with_assistive_tools_keeps_its_check_and_reports_nothing() => Sta.Run(() =>
        AssertCurrentStyleStays(peer => ((IToggleProvider)peer.GetPattern(PatternInterface.Toggle)).Toggle()));

    private static void AssertCurrentStyleStays(Action<AutomationPeer> trigger)
    {
        var chosen = new List<PopStyle>();
        var menu = PopMenu.Create(PopStyle.Fan, new PopTheme(false, Accent), chosen.Add, () => { });
        var items = menu.Items.OfType<MenuItem>().ToList();

        // 連續兩次：第一次之後的狀態也要能再觸發。
        for (var i = 0; i < 2; i++)
        {
            trigger(new MenuItemAutomationPeer(items[1]));

            Assert.Equal([false, true, false], items.Take(3).Select(m => m.IsChecked));
            Assert.Empty(chosen);
        }
    }
}
