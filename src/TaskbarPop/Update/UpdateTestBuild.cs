#if UPDATE_TEST
using System.Globalization;

namespace TaskbarPop.Update;

/// <summary>
/// 只有測試版才有，正式版裡連變數的名稱都找不到。由環境變數決定網址、等待時間，以及閒置與全螢幕的判斷結果，
/// 因為在看不見的桌面執行時，問到的仍然是使用者的情況。時間的單位是秒；沒有設定的和正式版相同。
/// </summary>
internal static class UpdateTestBuild
{
    /// <summary>沒有設定時是 null，這時不更新，測試版才不會連到真的發布頁。</summary>
    public static UpdateAddresses? Addresses => Read("TASKBARPOP_UPDATE_URL") is { } url ? new UpdateAddresses(url, AllowHttp: true) : null;

    /// <summary>啟動多久之後才開始，以及多久看一次。</summary>
    public static UpdateTimes Apply(UpdateTimes times) =>
        Seconds("TASKBARPOP_UPDATE_WAIT") is { } wait ? times with { StartDelay = wait, Interval = wait } : times;

    public static UpdateConditions Apply(UpdateConditions conditions)
    {
        if (Seconds("TASKBARPOP_UPDATE_IDLE") is { } idle)
            conditions = conditions with { IdleTime = () => idle };
        if (Read("TASKBARPOP_UPDATE_FULLSCREEN") is { } fullScreen)
            conditions = conditions with { IsFullScreen = () => fullScreen == "1" };
        return conditions;
    }

    private static TimeSpan? Seconds(string variable) =>
        Read(variable) is { } text ? TimeSpan.FromSeconds(double.Parse(text, CultureInfo.InvariantCulture)) : null;

    private static string? Read(string variable) => Environment.GetEnvironmentVariable(variable) is { Length: > 0 } value ? value : null;
}
#endif
