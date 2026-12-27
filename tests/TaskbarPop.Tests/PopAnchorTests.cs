using System.Windows;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

public class PopAnchorTests
{
    private static readonly ScreenInfo Screen =
        new(new Rect(-2560, 0, 2560, 1440), new Rect(-2560, 0, 2560, 1392), 1, 8.33);

    [Fact]
    public void Button_gives_its_centre_and_the_work_area_gives_the_taskbar_top()
    {
        var button = new Rect(-1300, 1394, 44, 44);

        var anchor = PopAnchor.FromButton(button, Screen);

        Assert.Equal(new Point(-1278, 1416), anchor.IconCenter);
        Assert.Equal(1392, anchor.TaskbarTop);
        Assert.Equal(button, anchor.Button);
    }

    [Fact]
    public void Without_a_button_the_taskbar_below_the_cursor_is_used()
    {
        var anchor = PopAnchor.FromCursor(new Point(-500, 300), Screen);

        Assert.Equal(new Point(-500, 1416), anchor.IconCenter);
        Assert.Equal(1392, anchor.TaskbarTop);
        Assert.Equal(new Rect(-524, 1392, 48, 48), anchor.Button);
    }

    [Fact]
    public void Auto_hidden_taskbar_is_assumed_to_be_48_high_at_the_screen_scale()
    {
        var bounds = new Rect(0, 0, 3840, 2160);

        var anchor = PopAnchor.FromCursor(new Point(1000, 2100), new ScreenInfo(bounds, bounds, 1.5, 16.67));

        Assert.Equal(2088, anchor.TaskbarTop);
        Assert.Equal(new Point(1000, 2124), anchor.IconCenter);
    }

    [Fact]
    public void Nearest_button_wins_when_every_screen_has_one()
    {
        var left = new Rect(-1300, 1394, 44, 44);
        var right = new Rect(1260, 1394, 44, 44);

        Assert.Equal(left, TaskbarLocator.Nearest([right, left], new Point(-900, 1410)));
        Assert.Equal(right, TaskbarLocator.Nearest([left, right], new Point(900, 1410)));
    }

    [Fact]
    public void Buttons_without_an_area_are_ignored()
    {
        var button = new Rect(1260, 1394, 44, 44);

        Assert.Equal(button, TaskbarLocator.Nearest([Rect.Empty, new Rect(0, 0, 0, 0), button], new Point(0, 0)));
        Assert.Null(TaskbarLocator.Nearest([Rect.Empty], new Point(0, 0)));
    }
}
