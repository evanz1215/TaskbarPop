using System.Windows;
using TaskbarPop.Core;

namespace TaskbarPop.Tests;

public class PopSpringTests
{
    private static readonly Vector Origin = new(100, 200);

    private static void AssertPose(PopPose expected, PopPose actual)
    {
        Assert.Equal(expected.OffsetX, actual.OffsetX, 0.0001);
        Assert.Equal(expected.OffsetY, actual.OffsetY, 0.0001);
        Assert.Equal(expected.Scale, actual.Scale, 0.0001);
        Assert.Equal(expected.Opacity, actual.Opacity, 0.0001);
    }

    [Theory]
    [InlineData(-1, 0)]
    [InlineData(0, 0)]
    [InlineData(0.05, 0.2342924)]
    [InlineData(0.1, 0.5976212)]
    [InlineData(0.2, 0.9859796)]
    [InlineData(0.275, 1.0315438)]
    [InlineData(0.4, 1.0080127)]
    public void Spring_matches_the_reference_curve(double t, double expected) =>
        Assert.Equal(expected, PopSpring.Spring(t), 0.000001);

    [Fact]
    public void Spring_ends_exactly_at_one() => Assert.Equal(1.0, PopSpring.Spring(0.62));

    [Theory]
    [InlineData("Smooth", 0.50675, 0.70)]
    [InlineData("Soft", 0.59762, 0.62)]
    [InlineData("Bouncy", 0.70134, 0.95)]
    public void Each_feel_has_its_own_curve_and_length(string feelName, double atTenth, double seconds)
    {
        var feel = Enum.Parse<PopFeel>(feelName);

        Assert.Equal(0.0, PopSpring.Spring(0, feel));
        Assert.Equal(atTenth, PopSpring.Spring(0.1, feel), 0.0001);
        Assert.NotEqual(1.0, PopSpring.Spring(seconds - 0.001, feel));
        Assert.Equal(1.0, PopSpring.Spring(seconds, feel));
    }

    [Fact]
    public void Delay_grows_from_the_middle_outwards() =>
        Assert.Equal([0.024, 0.008, 0.008, 0.024], Enumerable.Range(0, 4).Select(k => Math.Round(PopSpring.Delay(k, 4), 6)));

    [Theory]
    [InlineData("Circle")]
    [InlineData("Bare")]
    public void Separate_items_move_faster_up_than_sideways(string styleName)
    {
        var style = Enum.Parse<PopStyle>(styleName);

        // spring(0.1) = 0.5976212、spring(0.09) = 0.5299619
        AssertPose(new PopPose(47.00381, 80.47575, 0.7384538, 1), PopSpring.OpenItem(style, 1, 3, Origin, 0.1));
        AssertPose(new PopPose(47.00381, 80.47575, 0.7384538, 1), PopSpring.OpenItem(style, 0, 3, Origin, 0.116));
        AssertPose(new PopPose(100, 200, 0.35, 0), PopSpring.OpenItem(style, 0, 3, Origin, 0.016));
    }

    [Fact]
    public void Fan_items_follow_the_plate_without_delay()
    {
        AssertPose(new PopPose(40.23788, 80.47575, 0.5976212, 1), PopSpring.OpenItem(PopStyle.Fan, 0, 6, Origin, 0.1));
        AssertPose(new PopPose(0, 0, 0.5976212, 1), PopSpring.OpenPlate(0.1));
        AssertPose(new PopPose(0, 0, 0.02, 0.2), PopSpring.OpenPlate(0.01));
        AssertPose(new PopPose(0, 0, 0.02, 0), PopSpring.OpenPlate(0));
    }

    [Theory]
    [InlineData("Circle")]
    [InlineData("Fan")]
    [InlineData("Bare")]
    public void Opening_ends_exactly_in_place_even_for_the_most_delayed_item(string styleName)
    {
        var rest = new PopPose(0, 0, 1, 1);

        Assert.Equal(rest, PopSpring.OpenItem(Enum.Parse<PopStyle>(styleName), 0, 12, Origin, 0.62));
        Assert.Equal(rest, PopSpring.OpenPlate(0.62));
    }

    [Fact]
    public void Closing_starts_where_the_item_is_and_ends_at_the_icon()
    {
        var from = new PopPose(10, 20, 0.8, 0.5);

        AssertPose(from, PopSpring.Close(from, Origin, 0.35, 0));
        // u = 0.5：easeIn = 0.25 × (1.1 − 1.2) = −0.025，先微微往外再收
        AssertPose(new PopPose(7.75, 15.5, 0.81125, 0.5), PopSpring.Close(from, Origin, 0.35, 0.105));
        // u = 0.9：easeIn = 0.81 × 0.78 = 0.6318，淡出剩一半
        AssertPose(new PopPose(66.862, 133.724, 0.51569, 0.25), PopSpring.Close(from, Origin, 0.35, 0.189));
        AssertPose(new PopPose(100, 200, 0.35, 0), PopSpring.Close(from, Origin, 0.35, 0.21));
        AssertPose(new PopPose(100, 200, 0.35, 0), PopSpring.Close(from, Origin, 0.35, 1));
    }

    [Fact]
    public void Fan_closes_into_the_icon_and_the_others_shrink_to_their_start_size()
    {
        Assert.Equal(0.02, PopSpring.CloseEndScale(PopStyle.Fan));
        Assert.Equal(0.35, PopSpring.CloseEndScale(PopStyle.Circle));
        Assert.Equal(0.35, PopSpring.CloseEndScale(PopStyle.Bare));
    }
}
