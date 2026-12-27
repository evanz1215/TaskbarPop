using System.Windows;
using TaskbarPop.Core;

namespace TaskbarPop.Tests;

public class FanLayoutTests
{
    private const double WorkLeft = -1920;
    private const double WorkRight = 0;
    private const double Middle = -960;

    public static TheoryData<int> AllCounts => [.. Enumerable.Range(1, 12)];

    private static FanLayoutResult At(int count, double iconX) => FanLayout.Compute(count, iconX, WorkLeft, WorkRight);

    private static void AssertPoints(double[] expected, IEnumerable<Point> actual)
    {
        var flat = actual.SelectMany(p => new[] { p.X, p.Y }).ToArray();
        Assert.Equal(expected.Length, flat.Length);
        for (var i = 0; i < expected.Length; i++)
            Assert.Equal(expected[i], flat[i], 0.001);
    }

    [Fact]
    public void One_item_sits_straight_above_the_icon()
    {
        var layout = At(1, Middle);

        AssertPoints([0, -150], layout.Items);
        Assert.Equal(new Rect(-40, -190, 80, 80), layout.Bounds);
        Assert.Equal(new FanArc(new Point(0, -18), 132, 0, 0), Assert.Single(layout.Arcs));
    }

    [Fact]
    public void Four_items_form_one_arc() => AssertPoints(
        [-92.977, -111.6978, -34, -145.5461, 34, -145.5461, 92.977, -111.6978],
        At(4, Middle).Items);

    [Fact]
    public void Seven_items_are_three_inside_and_four_outside() => AssertPoints(
        [
            -65.7056, -132.4848, 0, -150, 65.7056, -132.4848,
            -98.2952, -199.036, -34, -221.1748, 34, -221.1748, 98.2952, -199.036,
        ],
        At(7, Middle).Items);

    [Fact]
    public void Twelve_items_are_five_inside_and_seven_outside() => AssertPoints(
        [
            -113.9741, -84.5876, -65.7056, -132.4848, 0, -150, 65.7056, -132.4848, 113.9741, -84.5876,
            -172.7668, -130.1947, -126.8269, -180.3297, -67.0674, -212.7767, 0, -224,
            67.0674, -212.7767, 126.8269, -180.3297, 172.7668, -130.1947,
        ],
        At(12, Middle).Items);

    [Theory]
    [MemberData(nameof(AllCounts))]
    public void Items_never_overlap_and_stay_above_the_taskbar(int count)
    {
        var items = At(count, Middle).Items;

        Assert.Equal(count, items.Count);
        for (var i = 0; i < count; i++)
        {
            Assert.InRange(items[i].Y + FanLayout.ItemDiameter / 2, double.MinValue, 0);
            for (var j = i + 1; j < count; j++)
                Assert.InRange((items[i] - items[j]).Length, 62, double.MaxValue);
        }
    }

    [Theory]
    [MemberData(nameof(AllCounts))]
    public void Icon_at_either_edge_shifts_the_whole_group_into_the_work_area(int count)
    {
        var middle = At(count, Middle);
        Assert.Equal(0, middle.ShiftX);

        foreach (var iconX in new[] { WorkLeft + 24, WorkRight - 24 })
        {
            var layout = At(count, iconX);
            // 剛好貼齊那一側的邊界，留白 11 也算在內。
            var gap = iconX < Middle
                ? iconX + layout.Items.Min(p => p.X) - 40 - WorkLeft
                : WorkRight - (iconX + layout.Items.Max(p => p.X) + 40);
            Assert.Equal(0, gap, 0.001);
            Assert.InRange(iconX + layout.Bounds.Left, WorkLeft - 0.001, WorkRight);
            Assert.InRange(iconX + layout.Bounds.Right, WorkLeft, WorkRight + 0.001);

            var expected = middle.Items.SelectMany(p => new[] { p.X + layout.ShiftX, p.Y }).ToArray();
            AssertPoints(expected, layout.Items);
        }
    }

    [Theory]
    [MemberData(nameof(AllCounts))]
    public void Arcs_run_through_the_items(int count)
    {
        var layout = At(count, WorkLeft + 24);
        var ends = layout.Arcs.SelectMany(a => new[] { OnArc(a, a.StartAngle), OnArc(a, a.EndAngle) }).ToArray();
        var inner = count <= 6 ? count : Math.Min(count / 2, 5);
        int[] indexes = count <= 6 ? [0, count - 1] : [0, inner - 1, inner, count - 1];

        AssertPoints([.. indexes.SelectMany(i => new[] { layout.Items[i].X, layout.Items[i].Y })], ends);
    }

    [Theory]
    [InlineData(0)]
    [InlineData(13)]
    public void Counts_outside_1_to_12_are_rejected(int count) =>
        Assert.Throws<ArgumentOutOfRangeException>(() => At(count, Middle));

    private static Point OnArc(FanArc arc, double angle) => new(
        arc.Center.X + arc.Radius * Math.Sin(angle), arc.Center.Y - arc.Radius * Math.Cos(angle));
}
