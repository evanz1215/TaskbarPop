using System.Windows;

namespace TaskbarPop.Core;

/// <summary>某一瞬間相對於展開後位置的位移、縮放與不透明度。</summary>
internal readonly record struct PopPose(double OffsetX, double OffsetY, double Scale, double Opacity);

/// <summary>時間單位都是秒；origin 是圖示中心減去該項目展開後的位置。</summary>
internal static class PopSpring
{
    public const double CloseSeconds = 0.21;
    public const double PlateMinScale = 0.02;
    public const double ItemMinScale = 0.35;

    /// <summary>
    /// 項目與底板離圖示中心最遠時，是展開後距離的幾倍：Q 彈彈到最高點，又剛好在那時收合而再往外一點。
    /// </summary>
    public static readonly double Farthest =
        (1 + Math.Exp(-Math.PI * BouncyDamping / Math.Sqrt(1 - BouncyDamping * BouncyDamping))) * (1 - EaseIn(4.0 / 11));

    private const double W = 17;
    private const double BouncyDamping = 0.52;
    private const double StaggerSeconds = 0.016;
    private const double FadeInSeconds = 0.05;
    private const double FadeOutPart = 0.2;

    private static readonly PopPose Rest = new(0, 0, 1, 1);

    /// <summary>展開全長；彈得越久的手感越長，停下時才不會跳一下。</summary>
    public static double OpenSeconds(PopFeel feel) => feel switch
    {
        PopFeel.Smooth => 0.70,
        PopFeel.Bouncy => 0.95,
        _ => 0.62,
    };

    public static double Spring(double t, PopFeel feel = PopFeel.Soft)
    {
        if (t <= 0)
            return 0;
        if (t >= OpenSeconds(feel))
            return 1;
        var damping = feel switch
        {
            PopFeel.Smooth => 1,
            PopFeel.Bouncy => BouncyDamping,
            _ => 0.74,
        };
        // 臨界阻尼時 d 是 0，欠阻尼公式會除以零。
        if (damping == 1)
            return 1 - Math.Exp(-W * t) * (1 + W * t);
        var d = W * Math.Sqrt(1 - damping * damping);
        return 1 - Math.Exp(-damping * W * t) * (Math.Cos(d * t) + damping * W / d * Math.Sin(d * t));
    }

    public static double EaseIn(double u) => u * u * (2.2 * u - 1.2);

    public static double Delay(int index, int count) => Math.Abs(index - (count - 1) / 2.0) * StaggerSeconds;

    public static PopPose OpenItem(
        PopStyle style, int index, int count, Vector origin, double elapsed, PopFeel feel = PopFeel.Soft)
    {
        // 有延遲的項目這時還差一點點，直接落定才不會停在半路。
        if (elapsed >= OpenSeconds(feel))
            return Rest;
        if (style == PopStyle.Fan)
        {
            var p = Spring(elapsed, feel);
            return new PopPose(origin.X * (1 - p), origin.Y * (1 - p), p, FadeIn(elapsed));
        }
        var t = elapsed - Delay(index, count);
        var y = Spring(t, feel);
        var x = Spring(t * 0.9, feel);
        return new PopPose(
            origin.X * (1 - x), origin.Y * (1 - y), ItemMinScale + (1 - ItemMinScale) * y, FadeIn(t));
    }

    /// <summary>底板以圖示中心為縮放原點，所以沒有位移。</summary>
    public static PopPose OpenPlate(double elapsed, PopFeel feel = PopFeel.Soft) => elapsed >= OpenSeconds(feel)
        ? Rest
        : new PopPose(0, 0, Math.Max(Spring(elapsed, feel), PlateMinScale), FadeIn(elapsed));

    /// <summary>從 from 走到圖示中心；底板的 origin 傳 (0, 0)。</summary>
    public static PopPose Close(PopPose from, Vector origin, double endScale, double elapsed)
    {
        var u = Math.Clamp(elapsed / CloseSeconds, 0, 1);
        var q = EaseIn(u);
        var fade = Math.Min(1, (1 - u) / FadeOutPart);
        return new PopPose(
            from.OffsetX + (origin.X - from.OffsetX) * q,
            from.OffsetY + (origin.Y - from.OffsetY) * q,
            Math.Max(from.Scale + (endScale - from.Scale) * q, 0),
            from.Opacity * fade);
    }

    public static double CloseEndScale(PopStyle style) => style == PopStyle.Fan ? PlateMinScale : ItemMinScale;

    private static double FadeIn(double t) => Math.Clamp(t / FadeInSeconds, 0, 1);
}
