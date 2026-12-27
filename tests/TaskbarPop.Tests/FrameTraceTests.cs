using TaskbarPop.UI;

namespace TaskbarPop.Tests;

public class FrameTraceTests
{
    [Fact]
    public void Percentile_is_the_smallest_value_covering_that_share()
    {
        var values = Enumerable.Range(1, 40).Select(i => (double)i).ToList();

        Assert.Equal(20, FrameTrace.Percentile(values, 0.5));
        Assert.Equal(38, FrameTrace.Percentile(values, 0.95));
        Assert.Equal(7, FrameTrace.Percentile([7], 0.95));
        Assert.Equal(0, FrameTrace.Percentile([], 0.95));
    }

    [Fact]
    public void Line_lists_every_number()
    {
        Assert.Equal(
            "dev Circle 展開 開啟耗時=87.50ms 暖機=46.20ms 畫面數=4 間隔中位數=8.30ms p95=17.00ms 更新週期=8.33ms",
            FrameTrace.Describe("dev Circle 展開", 87.5, 46.2, [17, 8.1, 8.3], 8.333));
        Assert.Equal(
            "dev Circle 收合 畫面數=2 間隔中位數=8.00ms p95=8.00ms 更新週期=8.33ms",
            FrameTrace.Describe("dev Circle 收合", null, null, [8], 8.333));
    }

    [Fact]
    public void Opening_by_a_click_also_lists_response_time_and_the_longest_early_interval() =>
        Assert.Equal(
            "dev Circle 展開 反應時間=180.25ms 開啟耗時=87.50ms 暖機=46.20ms 畫面數=2 間隔中位數=8.00ms p95=8.00ms 更新週期=8.33ms 開頭最長間隔=8.00ms",
            FrameTrace.Describe("dev Circle 展開", 87.5, 46.2, [8], 8.333, 180.25, 8));
}
