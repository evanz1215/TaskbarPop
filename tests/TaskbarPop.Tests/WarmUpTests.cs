using TaskbarPop.UI;

namespace TaskbarPop.Tests;

public class WarmUpTests
{
    private const double Refresh = 8;

    /// <summary>第幾格（從 0 起算）說可以開始；都沒有就回 -1。</summary>
    private static int StartsAt(params double[] frames)
    {
        var warmUp = new WarmUp(Refresh);
        return Array.FindIndex(frames, warmUp.Frame);
    }

    [Fact]
    public void Starts_after_three_steady_intervals_in_a_row() =>
        Assert.Equal(3, StartsAt(5, 13, 21, 29, 37));

    [Fact]
    public void Long_interval_starts_the_count_over() =>
        // 間隔 15、8、8、13、8、4、3（12 以內才算穩定）。
        Assert.Equal(7, StartsAt(0, 15, 23, 31, 44, 52, 56, 59));

    [Fact]
    public void Exactly_one_and_a_half_refreshes_is_steady() =>
        Assert.Equal(3, StartsAt(0, 12, 24, 36));

    [Fact]
    public void Gives_up_waiting_after_sixty_milliseconds()
    {
        Assert.Equal(4, StartsAt(0, 15, 30, 45, 60));
        Assert.Equal(-1, StartsAt(0, 15, 30, 45, 59.9));
    }

    [Fact]
    public void Late_first_frame_still_needs_one_before_it() =>
        Assert.Equal(1, StartsAt(80, 88));
}
