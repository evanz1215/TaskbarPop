using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using TaskbarPop.Core;

namespace TaskbarPop.UI;

/// <summary>視窗裡的內容：底板、項目、名稱，以及把動畫姿勢套上去。三種風格只差在底板與圖示大小。</summary>
internal sealed class FanView : Canvas
{
    private static readonly TimeSpan HintDelay = TimeSpan.FromSeconds(0.5);

    private readonly PopStyle _style;
    private readonly PopFeel _feel;
    private readonly FanFrame _frame;
    private readonly Vector[] _origins;
    private readonly PopPose[] _poses;
    private readonly PopPose[] _closingFrom;
    private readonly Image? _plate;
    private readonly MatrixTransform _platePose = new();
    private readonly NameTag _tag = new();
    private readonly HintTag _hint;
    private readonly bool _clickSwitches;
    private readonly TimeProvider _clock;
    private CancellationTokenSource _resting = new();
    private FanItem? _hovered;
    private bool _rested;
    private PopPose _plateNow;
    private PopPose _plateClosingFrom;
    private bool _keyboardMode;
    private bool _nudged;

    /// <param name="clock">停留提示用的時間，測試用。</param>
    public FanView(PopGroup group, IReadOnlyList<PopIcon> icons, PopSettings settings, PopTheme theme, FanFrame frame, bool animate,
        TimeProvider? clock = null)
    {
        var style = settings.Style;
        _clickSwitches = settings.WhenRunning == RunningChoice.Switch;
        _clock = clock ?? TimeProvider.System;
        _hint = new HintTag(theme.Palette);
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
            item.MouseEnter += (_, _) => Hover(item);
            item.MouseLeave += (_, _) =>
            {
                StopHovering();
                UpdateTag();
            };
            item.GotKeyboardFocus += (_, _) => UpdateTag();
            item.LostKeyboardFocus += (_, _) => UpdateTag();
            items.Add(item);
            Children.Add(item);
        }
        Items = items;
        Children.Add(_tag);
        Children.Add(_hint);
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
        StopHovering();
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
        var owner = _hovered ?? Items.FirstOrDefault(i => i.ShowRing);
        _tag.Show(owner, _frame.Width);
        if (owner is not null)
            FollowOwner(owner);
    }

    private async void Hover(FanItem item)
    {
        StopHovering();
        _hovered = item;
        UpdateTag();
        var stop = (_resting = new CancellationTokenSource()).Token;
        await Task.Delay(HintDelay, _clock, stop)
            .ConfigureAwait(ConfigureAwaitOptions.SuppressThrowing | ConfigureAwaitOptions.ContinueOnCapturedContext);
        if (stop.IsCancellationRequested)
            return;
        _rested = true;
        UpdateHint();
    }

    /// <summary>滑鼠離開項目，或這個畫面不再使用：收起停留提示，也不再計時。</summary>
    public void StopHovering()
    {
        _resting.Cancel();
        (_hovered, _rested) = (null, false);
        UpdateHint();
    }

    /// <summary>
    /// 停留夠久而且直接點會切換視窗時，在整組正上方提示怎麼開新視窗；放不下就不顯示。
    /// 小點可能比停留還晚到，所以改了 IsRunning 之後也要呼叫。
    /// </summary>
    public void UpdateHint()
    {
        if (!_rested || !_clickSwitches || _hovered is not { IsRunning: true })
        {
            _hint.Visibility = Visibility.Collapsed;
            return;
        }
        if (_hint.Visibility == Visibility.Visible)
            return;
        // 展開群組時不會重讀語言，所以顯示前才讀。
        _hint.Show(Texts.Reload());
        var size = _hint.DesiredSize;
        var right = _frame.Width - Math.Ceiling(size.Width * _frame.Scale) / _frame.Scale;
        var highestTag = _frame.Centers.Min(c => c.Y) - FanItem.Radius - NameTag.Gap - _tag.DesiredSize.Height;
        if (right < 0 || highestTag < size.Height)
        {
            _hint.Visibility = Visibility.Collapsed;
            return;
        }
        SetLeft(_hint, FanFrame.Snap(Math.Clamp(_frame.Arcs[0].Center.X - size.Width / 2, 0, right), _frame.Scale));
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

    /// <summary>不擋滑鼠的一行文字。</summary>
    private abstract class TextTag : Border
    {
        protected TextTag(double fontSize, double lineHeight, double padding)
        {
            Text = new TextBlock { FontSize = fontSize, LineHeight = lineHeight };
            Padding = new Thickness(9, padding, 9, padding);
            BorderThickness = new Thickness(1);
            CornerRadius = new CornerRadius(5);
            IsHitTestVisible = false;
            Visibility = Visibility.Collapsed;
            Child = Text;
        }

        protected TextBlock Text { get; }

        protected void Paint(PopPalette palette)
        {
            Text.Foreground = new SolidColorBrush(palette.Text);
            Background = new SolidColorBrush(palette.Plate);
            BorderBrush = new SolidColorBrush(palette.Edge);
        }

        /// <summary>量出需要的大小，放在 DesiredSize；收起時量不到，所以要先顯示。</summary>
        protected void MeasureNow() => Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
    }

    /// <summary>項目上方的名稱。</summary>
    private sealed class NameTag : TextTag
    {
        public const double Gap = 4;

        public NameTag() : base(fontSize: 12, lineHeight: 18, padding: 2) => Text.TextTrimming = TextTrimming.CharacterEllipsis;

        public FanItem? Owner { get; private set; }

        public void Show(FanItem? owner, double maxWidth)
        {
            Owner = owner;
            Visibility = owner is null ? Visibility.Collapsed : Visibility.Visible;
            if (owner is null)
                return;
            Text.Text = owner.Item.Name;
            Paint(owner.Palette);
            MaxWidth = maxWidth;
            MeasureNow();
        }
    }

    /// <summary>視窗最上面的停留提示。</summary>
    private sealed class HintTag : TextTag
    {
        public HintTag(PopPalette palette) : base(fontSize: 11, lineHeight: 15, padding: 1) => Paint(palette);

        public void Show(Texts texts)
        {
            Text.Text = texts.OpenNewWindowHint;
            if (Languages.FontFor(texts) is { } font)
                Text.FontFamily = new FontFamily(font);
            else
                Text.ClearValue(TextBlock.FontFamilyProperty);
            Visibility = Visibility.Visible;
            MeasureNow();
        }
    }
}
