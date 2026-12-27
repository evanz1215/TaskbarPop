using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using TaskbarPop.Core;

namespace TaskbarPop.UI;

internal sealed record PopIcon(BitmapSource Image, bool IsPale);

/// <summary>
/// 項目平常與滑過時的底，null 代表沒有底；RingRadius 是用鍵盤選到時外框的半徑；
/// DotOffset 是開著時的小點在項目中心下方多遠。
/// </summary>
internal sealed record ItemBack(BitmapSource? Normal, BitmapSource? Hover, double RingRadius, double DotOffset);

/// <summary>展開後的一個 App。</summary>
internal sealed class FanItem : Button
{
    public const double Radius = FanLayout.ItemDiameter / 2;

    private const double HoverZoom = 1.12;
    private const double DotRadius = 2;
    private static readonly Point Middle = new(Radius, Radius);
    private static readonly Duration ZoomTime = TimeSpan.FromMilliseconds(120);

    // 完全透明的像素收不到滑鼠，所以墊一層看不出來的底。
    internal static readonly Brush HitArea = Frozen(new SolidColorBrush(Color.FromArgb(1, 0, 0, 0)));

    private readonly BitmapSource _icon;
    private readonly ItemBack _back;
    private readonly double _scale;
    private readonly bool _animate;
    private readonly Pen _ring;
    private readonly ScaleTransform _zoom = new(1, 1, Radius, Radius);
    private readonly MatrixTransform _pose = new();
    private bool _showRing;
    private bool _isRunning;

    public FanItem(PopItem item, PopPalette palette, BitmapSource icon, ItemBack back, Color accent, double scale, bool animate)
    {
        (Item, Palette, _icon, _back, _scale, _animate) = (item, palette, icon, back, scale, animate);
        _ring = Frozen(new Pen(Frozen(new SolidColorBrush(accent)), 2));
        Template = null;
        FocusVisualStyle = null;
        Width = Height = FanLayout.ItemDiameter;
        RenderTransform = _pose;
        AutomationProperties.SetName(this, item.Name);
    }

    public PopItem Item { get; }

    public PopPalette Palette { get; }

    public Matrix Pose => _pose.Matrix;

    public bool ShowRing
    {
        get => _showRing;
        set
        {
            if (_showRing == value)
                return;
            _showRing = value;
            InvalidateVisual();
        }
    }

    /// <summary>App 有開著的視窗：下方畫小點，輔助工具也讀得到。展開後才知道結果，所以隨時可以改。</summary>
    public bool IsRunning
    {
        get => _isRunning;
        set
        {
            if (_isRunning == value)
                return;
            _isRunning = value;
            AutomationProperties.SetItemStatus(this, value ? Texts.Current.Running : "");
            InvalidateVisual();
        }
    }

    public void Apply(PopPose pose)
    {
        var k = pose.Scale;
        _pose.Matrix = new Matrix(k, 0, 0, k, Radius * (1 - k) + pose.OffsetX, Radius * (1 - k) + pose.OffsetY);
        Opacity = pose.Opacity;
    }

    protected override void OnRender(DrawingContext context)
    {
        context.DrawEllipse(HitArea, null, Middle, Radius, Radius);
        if ((IsMouseOver ? _back.Hover : _back.Normal) is { } back)
            context.DrawImage(back, Around(back));
        context.PushTransform(_zoom);
        context.DrawImage(_icon, Around(_icon));
        context.Pop();
        if (_isRunning)
            context.DrawEllipse(_ring.Brush, null, Middle + new Vector(0, _back.DotOffset), DotRadius, DotRadius);
        if (_showRing)
            context.DrawEllipse(null, _ring, Middle, _back.RingRadius, _back.RingRadius);
    }

    // 底的圖片含陰影，比項目大，不能用畫出來的範圍判斷。
    protected override HitTestResult? HitTestCore(PointHitTestParameters parameters) =>
        (parameters.HitPoint - Middle).Length <= Radius ? new PointHitTestResult(this, parameters.HitPoint) : null;

    protected override void OnPropertyChanged(DependencyPropertyChangedEventArgs e)
    {
        base.OnPropertyChanged(e);
        if (e.Property != IsMouseOverProperty)
            return;
        InvalidateVisual();
        var target = IsMouseOver ? HoverZoom : 1;
        var zoom = new DoubleAnimation(target, _animate ? ZoomTime : TimeSpan.Zero);
        _zoom.BeginAnimation(ScaleTransform.ScaleXProperty, zoom);
        _zoom.BeginAnimation(ScaleTransform.ScaleYProperty, zoom);
    }

    private Rect Around(BitmapSource image)
    {
        var side = image.PixelWidth / _scale;
        return new Rect(Radius - side / 2, Radius - side / 2, side, side);
    }

    private static T Frozen<T>(T value) where T : Freezable
    {
        value.Freeze();
        return value;
    }
}
