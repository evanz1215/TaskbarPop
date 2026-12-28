using System.Windows;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using TaskbarPop.Core;
using TaskbarPop.Shell;
using TaskbarPop.UI;

namespace TaskbarPop.Settings;

/// <summary>外觀頁的預覽：一小塊桌面與工作列，用展開端的畫面與動畫展開一個群組。</summary>
internal sealed class PreviewStage : Canvas
{
    private const double StageWidth = 372;
    private const double StageHeight = 320;
    private const double TaskbarHeight = 48;
    private const double ButtonSize = 42;
    private const double GroupIconSize = 28;
    private const int MaxApps = 6;

    private readonly StaThread _shell;
    private readonly string _themeKey;
    private readonly Image _groupIcon = new() { Width = GroupIconSize, Height = GroupIconSize };
    private readonly Border _button;
    private readonly Border _taskbar;
    private Scene? _scene;
    private IReadOnlyList<PopItem> _items = [];
    private IReadOnlyList<PopIcon> _icons = [];
    private string? _ownIcon;
    private BitmapSource? _ownImage;
    private TimeSpan? _startedAt;

    /// <param name="themeKey">Windows 記錄深淺色的機碼。</param>
    public PreviewStage(StaThread shell, string themeKey = PopTheme.PersonalizeKey)
    {
        (_shell, _themeKey) = (shell, themeKey);
        (Width, Height) = (StageWidth, StageHeight);
        Clip = new RectangleGeometry(new Rect(0, 0, StageWidth, StageHeight), 8, 8);
        Background = new LinearGradientBrush
        {
            MappingMode = BrushMappingMode.Absolute,
            StartPoint = new Point(113, -41),
            EndPoint = new Point(259, 361),
            GradientStops =
            {
                new GradientStop(Color.FromRgb(0x0B, 0x3A, 0x75), 0),
                new GradientStop(Color.FromRgb(0x2F, 0x7F, 0xC9), 0.55),
                new GradientStop(Color.FromRgb(0x8C, 0xC4, 0xEE), 1),
            },
        };
        _button = new Border
        {
            Width = ButtonSize,
            Height = ButtonSize,
            CornerRadius = new CornerRadius(5),
            HorizontalAlignment = HorizontalAlignment.Center,
            Child = _groupIcon,
        };
        _taskbar = new Border { Width = StageWidth, Height = TaskbarHeight, BorderThickness = new Thickness(0, 1, 0, 0), Child = _button };
        SetTop(_taskbar, StageHeight - TaskbarHeight);
        // 展開的內容要像從工作列後方冒出來。
        SetZIndex(_taskbar, 1);
        Children.Add(_taskbar);
        // 換主題時 WPF 會重做範本，這塊畫面離開後馬上又放回來，也會收到通知；那時要繼續播，否則會停在還沒展開的樣子。
        Unloaded += (_, _) =>
        {
            if (PresentationSource.FromVisual(this) is null)
                Stop();
        };
    }

    /// <summary>展開的內容；沒有任何 App 時是 null。</summary>
    public FanView? View { get; private set; }

    /// <summary>還在播動畫。</summary>
    public bool IsPlaying => _startedAt is not null;

    /// <param name="group">沒有任何群組有 App 時是 null，只顯示工作列。</param>
    /// <param name="play">false 時直接顯示結果，內容沒變就什麼都不做。</param>
    public async void Show(PopGroup? group, PopSettings settings, bool play)
    {
        var scene = new Scene(group, settings, PopTheme.Current(settings.Theme, _themeKey), VisualTreeHelper.GetDpi(this).DpiScaleX);
        if (!play && scene == _scene)
            return;
        _scene = scene;
        IReadOnlyList<PopItem> items = [.. (group?.Items ?? []).Take(MaxApps)];
        if (!items.SequenceEqual(_items) || group?.Icon != _ownIcon)
        {
            var (icons, own) = await _shell.Run(() => (items.Select(LoadIcon).ToList(), CustomIcons.Load(group?.Icon, CustomIcons.Side)));
            // 載入時又要顯示別的內容，由那一次處理。
            if (!ReferenceEquals(scene, _scene))
                return;
            (_items, _icons, _ownIcon, _ownImage) = (items, icons, group?.Icon, own);
        }
        Stop();
        Draw(scene);
        if (play && View is not null && SystemParameters.ClientAreaAnimation)
        {
            View.PoseOpening(0);
            _startedAt = TimeSpan.Zero;
            CompositionTarget.Rendering += OnFrame;
        }
    }

    // 只是示範，輔助工具不需要讀到裡面的 App。
    protected override AutomationPeer OnCreateAutomationPeer() => new StagePeer(this);

    private static PopIcon LoadIcon(PopItem item)
    {
        var image = ShellIcon.Load(item);
        return new PopIcon(image, IconTone.IsPale(image));
    }

    private void Draw(Scene scene)
    {
        var (light, scale) = (scene.Theme.IsLight, scene.Scale);
        _taskbar.Background = new SolidColorBrush(light ? Color.FromRgb(0xEE, 0xEE, 0xEE) : Color.FromRgb(0x20, 0x20, 0x20));
        _taskbar.BorderBrush = new SolidColorBrush(light ? Color.FromRgb(0xD6, 0xD6, 0xD6) : Color.FromRgb(0x38, 0x38, 0x38));
        _button.Background = new SolidColorBrush(scene.Theme.Palette.Hover);
        _button.Visibility = _items.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        Children.Remove(View);
        View = null;
        if (scene.Group is null)
            return;

        var pixels = PopRaster.EvenPixels(GroupIconSize, scale);
        _groupIcon.Source = _ownImage is null ? GroupIcon.Render([.. _icons.Select(i => i.Image)], pixels) : CustomIcons.Fit(_ownImage, pixels);
        // 把這塊畫面當成一個螢幕，位置就由展開端的程式算。
        var screen = new ScreenInfo(
            new Rect(0, 0, StageWidth * scale, StageHeight * scale),
            new Rect(0, 0, StageWidth * scale, (StageHeight - TaskbarHeight) * scale), scale, 0);
        var frame = FanFrame.Compute(_items.Count, PopAnchor.FromCursor(new Point(StageWidth * scale / 2, 0), screen));
        View = new FanView(scene.Group, _icons, scene.Settings, scene.Theme, frame, SystemParameters.ClientAreaAnimation);
        foreach (var item in View.Items)
            item.Focusable = false;
        SetLeft(View, frame.Pixels.X / scale);
        SetTop(View, frame.Pixels.Y / scale);
        Children.Add(View);
    }

    private void OnFrame(object? sender, EventArgs e)
    {
        var now = ((RenderingEventArgs)e).RenderingTime;
        if (_startedAt == TimeSpan.Zero)
            _startedAt = now;
        var elapsed = (now - _startedAt!.Value).TotalSeconds;
        View!.PoseOpening(elapsed);
        if (elapsed >= PopSpring.OpenSeconds(_scene!.Settings.Feel))
            Stop();
    }

    /// <summary>不播時不接收畫面通知，否則 WPF 會一直重畫。</summary>
    private void Stop()
    {
        CompositionTarget.Rendering -= OnFrame;
        _startedAt = null;
    }

    private sealed record Scene(PopGroup? Group, PopSettings Settings, PopTheme Theme, double Scale);

    private sealed class StagePeer(PreviewStage owner) : FrameworkElementAutomationPeer(owner)
    {
        protected override List<AutomationPeer>? GetChildrenCore() => null;

        protected override bool IsControlElementCore() => false;

        protected override bool IsContentElementCore() => false;
    }
}
