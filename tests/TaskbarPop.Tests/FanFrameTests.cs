using System.Windows;
using TaskbarPop.Core;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

public class FanFrameTests
{
    private static PopAnchor Anchor(double iconX, double scale = 1, double taskbar = 48)
    {
        var screen = new ScreenInfo(new Rect(0, 0, 2560, 1440), new Rect(0, 0, 2560, 1440 - taskbar * scale), scale, 8.33);
        return PopAnchor.FromCursor(new Point(iconX, 1400), screen);
    }

    [Fact]
    public void Window_ends_at_the_taskbar_and_the_icon_lies_below_it()
    {
        var frame = FanFrame.Compute(1, Anchor(1000));

        // 一個項目：外框寬 80，左右各加 60。項目最高點（含滑過時的邊）在圖示中心上方 205，
        // 彈到最遠是 1.1478 × 1.0529 倍，減掉圖示在工作列上緣下方的 24，上方要 224；
        // 項目上緣在 179，再加名稱與停留提示的 49 是 228。
        Assert.Equal(new Int32Rect(900, 1164, 200, 228), frame.Pixels);
        Assert.Equal(new Point(100, 252), frame.Icon);
        Assert.Equal([new Point(100, 78)], frame.Centers);
        Assert.Equal(new Point(100, 210), Assert.Single(frame.Arcs).Center);
    }

    /// <param name="before">還沒有停留提示時的視窗高度，實體像素。</param>
    /// <param name="highest">那時最高的項目中心在工作列上緣上方多遠，實體像素。</param>
    [Theory]
    [InlineData(1, 32, 1, 223, 228, 150)]
    [InlineData(3, 32, 1, 223, 228, 150)]
    [InlineData(5, 32, 1, 223, 228, 150)]
    [InlineData(6, 32, 1, 223, 224, 146)]
    [InlineData(8, 32, 1, 312, 312, 221)]
    [InlineData(12, 32, 1, 312, 312, 224)]
    [InlineData(1, 48, 1, 224, 228, 150)]
    [InlineData(5, 48, 1, 224, 228, 150)]
    [InlineData(6, 48, 1, 224, 224, 146)]
    [InlineData(8, 48, 1, 314, 314, 221)]
    [InlineData(12, 48, 1, 314, 314, 224)]
    [InlineData(1, 32, 1.5, 334, 342, 225)]
    [InlineData(5, 32, 1.5, 334, 342, 225)]
    [InlineData(6, 32, 1.5, 334, 336, 218)]
    [InlineData(8, 32, 1.5, 468, 468, 332)]
    [InlineData(1, 48, 1.5, 336, 342, 225)]
    [InlineData(6, 48, 1.5, 336, 336, 218)]
    [InlineData(12, 48, 1.5, 470, 470, 336)]
    // 125% 時最高的項目剛好落在兩個像素中間，只加高視窗會讓它差 1 像素。
    [InlineData(1, 32, 1.25, 278, 285, 188)]
    [InlineData(5, 48, 1.25, 280, 285, 188)]
    public void Room_for_the_hint_only_raises_the_top(int count, double taskbar, double scale, int before, int height, int highest)
    {
        var anchor = Anchor(1280, scale, taskbar);
        var frame = FanFrame.Compute(count, anchor);

        Assert.Equal(height, frame.Pixels.Height);
        Assert.InRange((height - before) / scale, 0, 6);
        Assert.Equal(anchor.TaskbarTop, frame.Pixels.Y + height);
        Assert.Equal(anchor.TaskbarTop - highest, frame.Pixels.Y + frame.Centers.Min(c => c.Y) * scale, 0.001);
        Assert.Equal(anchor.IconCenter.Y, frame.Pixels.Y + frame.Icon.Y * scale, 0.001);
        Assert.All(frame.Arcs, a => Assert.Equal(anchor.TaskbarTop - 18 * scale, frame.Pixels.Y + a.Center.Y * scale, 0.001));
    }

    [Theory]
    [InlineData(1.25)]
    [InlineData(1.5)]
    [InlineData(2)]
    public void Scaled_screens_use_physical_pixels_outside_and_whole_pixel_centres_inside(double scale)
    {
        var frame = FanFrame.Compute(4, Anchor(1001, scale));

        Assert.Equal(1440 - 48 * scale, frame.Pixels.Y + frame.Pixels.Height);
        Assert.Equal(1001, frame.Pixels.X + frame.Icon.X * scale, 0.001);
        foreach (var center in frame.Centers)
        {
            Assert.Equal(Math.Round(center.X * scale), center.X * scale, 0.001);
            Assert.Equal(Math.Round(center.Y * scale), center.Y * scale, 0.001);
        }
        // 相鄰兩個項目相距 68 DIP，對齊像素後最多差 1 像素。
        Assert.Equal(68, (frame.Centers[2] - frame.Centers[1]).Length, 1.001 / scale);
    }

    [Theory]
    [InlineData(24)]
    [InlineData(2536)]
    public void Near_an_edge_the_window_stays_on_the_screen_and_still_contains_the_icon(double iconX)
    {
        var frame = FanFrame.Compute(6, Anchor(iconX));

        Assert.InRange(frame.Pixels.X, 0, 2560 - frame.Pixels.Width);
        Assert.Equal(iconX, frame.Pixels.X + frame.Icon.X, 0.001);
        Assert.InRange(frame.Icon.X, 0, frame.Width);
        foreach (var center in frame.Centers)
            Assert.InRange(center.X, 40 - 0.5, frame.Width - 40 + 0.5);
    }

    public static TheoryData<string, string, double, double> Motions()
    {
        var data = new TheoryData<string, string, double, double>();
        foreach (var style in Enum.GetNames<PopStyle>())
        foreach (var feel in Enum.GetNames<PopFeel>())
        foreach (var scale in new[] { 1, 1.5 })
        foreach (var iconX in new[] { 24 * scale, 1280, 2560 - 24 * scale })
            data.Add(style, feel, scale, iconX);
        return data;
    }

    [Theory]
    [MemberData(nameof(Motions))]
    public void Nothing_leaves_the_window_while_opening(string styleName, string feelName, double scale, double iconX)
    {
        var (style, feel) = (Enum.Parse<PopStyle>(styleName), Enum.Parse<PopFeel>(feelName));
        for (var count = 1; count <= 12; count++)
        {
            var frame = FanFrame.Compute(count, Anchor(iconX, scale));
            for (var ms = 0; ms <= 1000; ms += 4)
                AssertInside(frame, style, OpenPoses(frame, style, feel, ms / 1000.0), iconX == 1280, $"{count} 個、{ms}ms");
        }
    }

    [Theory]
    [InlineData("Circle")]
    [InlineData("Fan")]
    [InlineData("Bare")]
    public void Nothing_leaves_the_window_when_closed_at_any_moment(string styleName)
    {
        var style = Enum.Parse<PopStyle>(styleName);
        for (var count = 1; count <= 12; count++)
        {
            var frame = FanFrame.Compute(count, Anchor(1280));
            // 彈過頭最多的手感，在最高點（約 216ms）前後開始收合。
            for (var from = 100; from <= 400; from += 4)
            {
                var (items, plate) = OpenPoses(frame, style, PopFeel.Bouncy, from / 1000.0);
                for (var ms = 0; ms <= 212; ms += 4)
                {
                    var end = PopSpring.CloseEndScale(style);
                    PopPose[] closing = [.. items.Select((p, i) =>
                        PopSpring.Close(p, frame.Icon - frame.Centers[i], end, ms / 1000.0))];
                    AssertInside(frame, style, (closing, PopSpring.Close(plate, default, end, ms / 1000.0)), true,
                        $"{count} 個、{from}ms 時收合、再 {ms}ms");
                }
            }
        }
    }

    [Theory]
    [MemberData(nameof(Motions))]
    public void Settling_moves_nothing_by_more_than_half_a_unit(string styleName, string feelName, double scale, double iconX)
    {
        var (style, feel) = (Enum.Parse<PopStyle>(styleName), Enum.Parse<PopFeel>(feelName));
        var seconds = PopSpring.OpenSeconds(feel);
        for (var count = 1; count <= 12; count++)
        {
            var frame = FanFrame.Compute(count, Anchor(iconX, scale));
            var (items, plate) = OpenPoses(frame, style, feel, seconds - 0.000001);
            Assert.All(items, p => Assert.InRange(new Vector(p.OffsetX, p.OffsetY).Length, 0.0000001, 0.5));
            // 底板離圖示最遠的角落位移最大。
            var area = PlateArea(frame);
            var farthest = new[] { area.TopLeft, area.TopRight }.Max(c => (c - frame.Icon).Length);
            Assert.InRange(Math.Abs(1 - plate.Scale) * farthest, 0.0000001, 0.5);

            (items, plate) = OpenPoses(frame, style, feel, seconds);
            Assert.All(items.Append(plate), p => Assert.Equal(new PopPose(0, 0, 1, 1), p));
        }
    }

    private static (PopPose[] Items, PopPose Plate) OpenPoses(FanFrame frame, PopStyle style, PopFeel feel, double elapsed) =>
        ([.. frame.Centers.Select((c, i) =>
            PopSpring.OpenItem(style, i, frame.Centers.Count, frame.Icon - c, elapsed, feel))],
        PopSpring.OpenPlate(elapsed, feel));

    /// <summary>展開後底板連同邊的範圍；下緣不檢查，用工作列上緣代替。</summary>
    private static Rect PlateArea(FanFrame frame)
    {
        // 底板寬 56，邊 1。
        const int half = 29;
        var ends = frame.Arcs.SelectMany(a => new[] { a.StartAngle, a.EndAngle }.Select(r => a.Center.X + a.Radius * Math.Sin(r))).ToList();
        return new Rect(
            new Point(ends.Min() - half, frame.Arcs.Min(a => a.Center.Y - a.Radius) - half),
            new Point(ends.Max() + half, frame.Height));
    }

    /// <summary>靠邊時（inMiddle 是 false）左右可以超出，但只限視窗已經貼齊螢幕邊緣的那一側。</summary>
    private static void AssertInside(
        FanFrame frame, PopStyle style, (PopPose[] Items, PopPose Plate) poses, bool inMiddle, string when)
    {
        // 圓形底滑過時有 2 的邊。
        var areas = poses.Items.Select((p, i) =>
        {
            var (center, reach) = (frame.Centers[i] + new Vector(p.OffsetX, p.OffsetY), 31 * p.Scale);
            return new Rect(center.X - reach, center.Y - reach, 2 * reach, 2 * reach);
        }).ToList();
        if (style == PopStyle.Fan)
        {
            var (area, k) = (PlateArea(frame), poses.Plate.Scale);
            areas.Add(new Rect(frame.Icon + (area.TopLeft - frame.Icon) * k, frame.Icon + (area.BottomRight - frame.Icon) * k));
        }
        const double rounding = 0.000001;
        Assert.True(areas.Min(a => a.Top) >= -rounding, $"{when}：上方超出 {-areas.Min(a => a.Top)}");
        if (inMiddle || frame.Pixels.X > 0)
            Assert.True(areas.Min(a => a.Left) >= -rounding, $"{when}：左邊超出 {-areas.Min(a => a.Left)}");
        if (inMiddle || frame.Pixels.X + frame.Pixels.Width < 2560)
            Assert.True(areas.Max(a => a.Right) <= frame.Width + rounding, $"{when}：右邊超出 {areas.Max(a => a.Right) - frame.Width}");
    }
}
