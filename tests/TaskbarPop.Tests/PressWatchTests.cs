using TaskbarPop.UI;

namespace TaskbarPop.Tests;

public class PressWatchTests
{
    private const short Held = unchecked((short)0x8000);
    private const short PressedSinceLastCall = 1;

    [Fact]
    public void Button_already_held_at_the_start_is_not_a_new_press()
    {
        short state = Held;
        var watch = new PressWatch(_ => state);

        Assert.False(watch.Poll());
        state = 0;
        Assert.False(watch.Poll());
        state = Held;
        Assert.True(watch.Poll());
        Assert.False(watch.Poll());
    }

    [Fact]
    public void Click_released_between_two_polls_still_counts()
    {
        short state = 0;
        var watch = new PressWatch(_ => state);

        state = PressedSinceLastCall;
        Assert.True(watch.Poll());
        state = 0;
        Assert.False(watch.Poll());
    }

    [Theory]
    [InlineData(0x01)]
    [InlineData(0x02)]
    [InlineData(0x04)]
    public void Left_right_and_middle_buttons_all_count(int button)
    {
        var pressed = false;
        var watch = new PressWatch(key => pressed && key == button ? Held : (short)0);

        pressed = true;
        Assert.True(watch.Poll());
    }
}
