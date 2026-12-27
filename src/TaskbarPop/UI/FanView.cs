using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using TaskbarPop.Core;

namespace TaskbarPop.UI;

/// <summary>視窗裡的內容：底板、項目、名稱，以及把動畫姿勢套上去。三種風格只差在底板與圖示大小。</summary>
internal sealed class FanView : Canvas
{
    private readonly PopStyle _style;
    private readonly PopFeel _feel;
    private readonly FanFrame _frame;
    private readonly Vector[] _origins;
    private readonly PopPose[] _poses;
    private readonly PopPose[] _closingFrom;
    private readonly Image? _plate;
    private readonly MatrixTransform _platePose = new();
    private readonly NameTag _tag = new();
    private PopPose _plateNow;
    private PopPose _plateClosingFrom;
    private bool _keyboardMode;
    private bool _nudged;

    public FanView(PopGroup group, IReadOnlyList<PopIcon> icons, PopSettings settings, PopTheme theme, FanFrame frame, bool animate)
    {
        var style = settings.Style;
        (_style, _feel, _frame) = (style, settings.Feel, frame);
        _origins = [.. frame.Centers.Select(c => frame.Icon - c)];
        _poses = new PopPose[frame.Centers.Count];
        _closingFrom = new PopPose[_poses.Length];

        if (style == PopStyle.Fan)
        {
            _plate = new Image
            {
                Source = PopRaster.Plate(frame, theme.Palette),
                Width = frame.Width,
                Height = frame.Height,
                Stretch = Stretch.Fill,
                IsHitTestVisible = false,
                RenderTransform = _platePose,
            };
            Children.Add(_plate);
        }

        var backs = new Dictionary<bool, ItemBack>();
        var items = new List<FanItem>();
        for (var i = 0; i < _poses.Length; i++)
        {
            var (image, pale) = icons[i];
            if (!backs.TryGetValue(pale, out var back))
                backs[pale] = back = BackFor(style, theme, pale, frame.Scale);
            var item = new FanItem(group.Items[i], theme.PaletteFor(pale), PopRaster.Icon(image, style, frame.Scale),
                back, theme.Accent, frame.Scale, animate);
            SetLeft(item, frame.Centers[i].X - FanItem.Radius);
            SetTop(item, frame.Centers[i].Y - FanItem.Radius);
            item.MouseEnter += (_, _) => UpdateTag();
            item.MouseLeave += (_, _) => UpdateTag();
            item.GotKeyboardFocus += (_, _) => UpdateTag();
            item.LostKeyboardFocus += (_, _) => UpdateTag();
            items.Add(item);
            Children.Add(item);
        }
        Items = items;
        Children.Add(_tag);
        Settle();
    }

    public IReadOnlyList<FanItem> Items { get; }

    public Matrix PlatePose => _platePose.Matrix;

    /// <summary>用鍵盤操作時才顯示焦點框。</summary>
    public bool KeyboardMode
    {
        get => _keyboardMode;
        set
        {
            _keyboardMode = value;
            UpdateTag();
        }
    }

    public int FocusedIndex => Items.ToList().FindIndex(i => i.IsKeyboardFocused);

    public void MoveFocus(int step)
    {
        KeyboardMode = true;
        var from = FocusedIndex;
        var next = from < 0 ? (step > 0 ? 0 : Items.Count - 1) : (from + step + Items.Count) % Items.Count;
        Items[next].Focus();
    }

    public void PoseOpening(double elapsed)
    {
        for (var i = 0; i < _poses.Length; i++)
            _poses[i] = PopSpring.OpenItem(_style, i, _poses.Length, _origins[i], elapsed, _feel);
        _plateNow = PopSpring.OpenPlate(elapsed, _feel);
        ApplyPoses();
    }

    public void Settle() => PoseOpening(PopSpring.OpenSeconds(_feel));

    /// <summary>更新一格畫面，內容真的有變但看不出來；移動前用來讓畫面間隔先穩定下來。</summary>
    public void Nudge()
    {
        _nudged = !_nudged;
        Opacity = _nudged ? 0.999 : 1;
    }

    public void EndNudging()
    {
        _nudged = false;
        Opacity = 1;
    }

    /// <summary>從現在的位置開始收，展開到一半也不會跳動。</summary>
    public void BeginClosing()
    {
        _poses.CopyTo(_closingFrom, 0);
        _plateClosingFrom = _plateNow;
        IsHitTestVisible = false;
        _tag.Visibility = Visibility.Collapsed;
    }

    public void PoseClosing(double elapsed)
    {
        var end = PopSpring.CloseEndScale(_style);
        for (var i = 0; i < _poses.Length; i++)
            _poses[i] = PopSpring.Close(_closingFrom[i], _origins[i], end, elapsed);
        _plateNow = PopSpring.Close(_plateClosingFrom, default, end, elapsed);
        ApplyPoses();
    }

    public bool IsOverItem(Point point)
    {
        for (var i = 0; i < _poses.Length; i++)
        {
            var center = _frame.Centers[i] + new Vector(_poses[i].OffsetX, _poses[i].OffsetY);
            if ((point - center).Length <= FanItem.Radius * _poses[i].Scale)
                return true;
        }
        return false;
    }

    // 展開前項目都還在視窗外，要有一個點留在視窗裡，暖機時才有東西可以更新。
    protected override void OnRender(DrawingContext context)
    {
        base.OnRender(context);
        context.DrawRectangle(FanItem.HitArea, null, new Rect(_frame.Centers[0], new Size(1, 1)));
    }

    private void ApplyPoses()
    {
        for (var i = 0; i < _poses.Length; i++)
            Items[i].Apply(_poses[i]);
        if (_plate is not null)
        {
            var (k, icon) = (_plateNow.Scale, _frame.Icon);
            _platePose.Matrix = new Matrix(k, 0, 0, k, icon.X * (1 - k), icon.Y * (1 - k));
            _plate.Opacity = _plateNow.Opacity;
        }
        if (_tag.Owner is { } owner)
            FollowOwner(owner);
    }

    private void UpdateTag()
    {
        foreach (var item in Items)
            item.ShowRing = _keyboardMode && item.IsKeyboardFocused;
        var owner = Items.FirstOrDefault(i => i.IsMouseOver) ?? Items.FirstOrDefault(i => i.ShowRing);
        _tag.Show(owner, _frame.Width);
        if (owner is not null)
            FollowOwner(owner);
    }

    private void FollowOwner(FanItem owner)
    {
        var i = Items.ToList().IndexOf(owner);
        var (center, pose, size) = (_frame.Centers[i], _poses[i], _tag.DesiredSize);
        var left = Math.Clamp(center.X - size.Width / 2, 0, Math.Max(0, _frame.Width - size.Width));
        var top = Math.Max(0, center.Y - FanItem.Radius - NameTag.Gap - size.Height);
        SetLeft(_tag, FanFrame.Snap(left + pose.OffsetX, _frame.Scale));
        SetTop(_tag, FanFrame.Snap(top + pose.OffsetY, _frame.Scale));
    }

    private static ItemBack BackFor(PopStyle style, PopTheme theme, bool pale, double scale)
    {
        // 小點放在滑過時放大的圖示與鍵盤外框之間，兩邊都不碰到；有底板的也不超出底板。
        const double onPlate = 21;
        const double belowBareIcon = 26;
        var palette = theme.PaletteFor(pale);
        return style switch
        {
            PopStyle.Circle => new ItemBack(
                PopRaster.Disc(palette.Plate, palette.Edge, 1, scale),
                PopRaster.Disc(palette.Hover, theme.Accent, 2, scale), FanItem.Radius + 3, onPlate),
            // 底板本身就是深色時，白色圖示不用再墊一層。
            PopStyle.Fan => new ItemBack(
                pale && theme.IsLight ? PopRaster.FlatDisc(palette.Plate, scale) : null,
                PopRaster.FlatDisc(palette.Hover, scale), PopTheme.PlateWidth / 2 - 3, onPlate),
            _ => new ItemBack(null, null, FanItem.Radius + 3, belowBareIcon),
        };
    }

    /// <summary>項目上方的名稱。</summary>
    private sealed class NameTag : Border
    {
        public const double Gap = 4;

        private readonly TextBlock _text = new()
        {
            FontSize = 12,
            LineHeight = 18,
            TextTrimming = TextTrimming.CharacterEllipsis,
        };

        public NameTag()
        {
            Padding = new Thickness(9, 2, 9, 2);
            BorderThickness = new Thickness(1);
            CornerRadius = new CornerRadius(5);
            IsHitTestVisible = false;
            Visibility = Visibility.Collapsed;
            Child = _text;
        }

        public FanItem? Owner { get; private set; }

        public void Show(FanItem? owner, double maxWidth)
        {
            Owner = owner;
            Visibility = owner is null ? Visibility.Collapsed : Visibility.Visible;
            if (owner is null)
                return;
            _text.Text = owner.Item.Name;
            _text.Foreground = new SolidColorBrush(owner.Palette.Text);
            Background = new SolidColorBrush(owner.Palette.Plate);
            BorderBrush = new SolidColorBrush(owner.Palette.Edge);
            MaxWidth = maxWidth;
            Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        }
    }
}
