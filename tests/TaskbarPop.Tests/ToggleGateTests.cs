using TaskbarPop.Core;

namespace TaskbarPop.Tests;

public class ToggleGateTests
{
    private static TimeSpan Ms(int value) => TimeSpan.FromMilliseconds(value);

    [Fact]
    public void Clicking_the_same_icon_closes_once_then_opens_again()
    {
        var gate = new ToggleGate();
        gate.OnClosedByDeactivation("dev", cursorOverOwnButton: true, Ms(5000));

        Assert.False(gate.ShouldOpen("dev", Ms(5100)));
        Assert.True(gate.ShouldOpen("dev", Ms(5200)));
    }

    [Theory]
    [InlineData(1000, false)]
    [InlineData(1001, true)]
    public void Only_requests_within_one_second_count_as_closing(int later, bool expected)
    {
        var gate = new ToggleGate();
        gate.OnClosedByDeactivation("dev", cursorOverOwnButton: true, Ms(5000));

        Assert.Equal(expected, gate.ShouldOpen("dev", Ms(5000 + later)));
    }

    [Fact]
    public void Opens_when_nothing_was_closed_or_the_cursor_was_elsewhere()
    {
        var gate = new ToggleGate();
        Assert.True(gate.ShouldOpen("dev", Ms(0)));

        gate.OnClosedByDeactivation("dev", cursorOverOwnButton: false, Ms(5000));
        Assert.True(gate.ShouldOpen("dev", Ms(5001)));
    }

    [Fact]
    public void Opening_another_group_forgets_the_closed_one()
    {
        var gate = new ToggleGate();
        gate.OnClosedByDeactivation("dev", cursorOverOwnButton: true, Ms(5000));

        Assert.True(gate.ShouldOpen("chat", Ms(5100)));
        Assert.True(gate.ShouldOpen("dev", Ms(5200)));
    }
}
