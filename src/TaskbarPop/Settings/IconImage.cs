using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using TaskbarPop.UI;

namespace TaskbarPop.Settings;

/// <summary>App 的圖示。淺色模式時，在淺色的圖示後面放深色圓角底，和展開時一樣才看得清楚。</summary>
internal sealed class IconImage : Image
{
    // 底比圖示大一圈，畫在外面，不佔用版面。
    private const double Spread = 3;
    private const double Corner = 6;

    public static readonly DependencyProperty IsPaleProperty = DependencyProperty.Register(
        nameof(IsPale), typeof(bool), typeof(IconImage),
        new FrameworkPropertyMetadata(false, FrameworkPropertyMetadataOptions.AffectsRender));

    // 從文字的顏色看目前是不是淺色模式；深淺色改變時資源會換掉，也就會重畫。
    private static readonly DependencyProperty TextBrushProperty = DependencyProperty.Register(
        "TextBrush", typeof(Brush), typeof(IconImage),
        new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    private static readonly Brush Plate = new SolidColorBrush(PopPalette.Dark.Plate);

    static IconImage() => Plate.Freeze();

    public IconImage() => SetResourceReference(TextBrushProperty, "TextFillColorPrimaryBrush");

    public bool IsPale
    {
        get => (bool)GetValue(IsPaleProperty);
        set => SetValue(IsPaleProperty, value);
    }

    private bool IsLightMode => GetValue(TextBrushProperty) is SolidColorBrush { Color.R: < 128 };

    protected override void OnRender(DrawingContext context)
    {
        if (IsPale && IsLightMode)
        {
            var plate = new Rect(RenderSize);
            plate.Inflate(Spread, Spread);
            context.DrawRoundedRectangle(Plate, null, plate, Corner, Corner);
        }
        base.OnRender(context);
    }
}
