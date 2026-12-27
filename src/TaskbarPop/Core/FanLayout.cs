using System.Windows;

namespace TaskbarPop.Core;

/// <summary>角度為弧度，0 是正上方，往右為正。</summary>
internal readonly record struct FanArc(Point Center, double Radius, double StartAngle, double EndAngle);

/// <summary>
/// 座標原點是「圖示中心 X、工作列上緣 Y」，向上為負，已含靠邊時的平移。
/// Items 由內圈到外圈、每圈由左到右；Arcs 由內到外，只有一個項目時起迄角相同。
/// </summary>
internal sealed record FanLayoutResult(
    IReadOnlyList<Point> Items,
    IReadOnlyList<FanArc> Arcs,
    Rect Bounds,
    double ShiftX);

internal static class FanLayout
{
    public const int MaxItems = 12;
    public const double ItemDiameter = 58;
    public const double Margin = 11;
    public const double InnerRadius = 132;
    public const double OuterRadius = 206;
    public const double CenterY = -18;

    private const double Chord = 68;
    private const int MaxInSingleRing = 6;
    private const int MaxInInnerRing = 5;

    public static FanLayoutResult Compute(
        int count, double iconCenterX, double workLeft, double workRight, double itemDiameter = ItemDiameter)
    {
        ArgumentOutOfRangeException.ThrowIfLessThan(count, 1);
        ArgumentOutOfRangeException.ThrowIfGreaterThan(count, MaxItems);

        var inner = count <= MaxInSingleRing ? count : Math.Min(count / 2, MaxInInnerRing);
        List<(int Count, double Radius)> rings = [(inner, InnerRadius)];
        if (count > inner)
            rings.Add((count - inner, OuterRadius));

        var items = new List<Point>(count);
        var arcs = new List<FanArc>(rings.Count);
        foreach (var ring in rings)
        {
            var step = 2 * Math.Asin(Chord / 2 / ring.Radius);
            var half = step * (ring.Count - 1) / 2;
            for (var k = 0; k < ring.Count; k++)
            {
                var angle = step * k - half;
                items.Add(new Point(ring.Radius * Math.Sin(angle), CenterY - ring.Radius * Math.Cos(angle)));
            }
            arcs.Add(new FanArc(new Point(0, CenterY), ring.Radius, -half, half));
        }

        var reach = itemDiameter / 2 + Margin;
        var bounds = new Rect(
            new Point(items.Min(p => p.X) - reach, items.Min(p => p.Y) - reach),
            new Point(items.Max(p => p.X) + reach, items.Max(p => p.Y) + reach));

        var shift = ShiftInto(iconCenterX + bounds.Left, iconCenterX + bounds.Right, workLeft, workRight);
        return new FanLayoutResult(
            [.. items.Select(p => new Point(p.X + shift, p.Y))],
            [.. arcs.Select(a => a with { Center = new Point(a.Center.X + shift, a.Center.Y) })],
            Rect.Offset(bounds, shift, 0),
            shift);
    }

    private static double ShiftInto(double left, double right, double workLeft, double workRight)
    {
        // 工作區比整組還窄時放中間，兩側超出一樣多。
        if (right - left > workRight - workLeft)
            return (workLeft + workRight - left - right) / 2;
        if (left < workLeft)
            return workLeft - left;
        return right > workRight ? workRight - right : 0;
    }
}
