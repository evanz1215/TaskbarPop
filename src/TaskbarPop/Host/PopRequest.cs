using System.Globalization;

namespace TaskbarPop.Host;

internal enum RequestKind { Group, Settings, Exit, CheckUpdate, UpdateNow, CancelUpdate }

/// <summary>送給常駐程式或設定視窗的要求。</summary>
/// <param name="GroupId">要展開的群組，或要在設定視窗選到的群組；沒有指定時是 null。</param>
/// <param name="ClientStartedUtc">使用者點擊後程序建立的時間，用來量反應時間；只有展開群組時才有。</param>
internal sealed record PopRequest(string? GroupId, DateTime ClientStartedUtc, RequestKind Kind = RequestKind.Group)
{
    private const string ExitText = "exit";
    private const string GroupText = "group";
    private const string SettingsText = "settings";
    private const string CheckUpdateText = "check-update";
    private const string UpdateNowText = "update-now";
    private const string CancelUpdateText = "cancel-update";

    public static readonly PopRequest Exit = new(null, default, RequestKind.Exit);

    /// <summary>檢查有沒有新版。這個和下面兩個由設定視窗送給常駐程式，結果寫在狀態檔。</summary>
    public static readonly PopRequest CheckUpdate = new(null, default, RequestKind.CheckUpdate);

    /// <summary>還沒下載就先下載，好了馬上安裝。</summary>
    public static readonly PopRequest UpdateNow = new(null, default, RequestKind.UpdateNow);

    /// <summary>停止下載。</summary>
    public static readonly PopRequest CancelUpdate = new(null, default, RequestKind.CancelUpdate);

    public static PopRequest Open(string groupId, DateTime clientStartedUtc) => new(groupId, clientStartedUtc);

    /// <summary>打開設定視窗；已經開著時帶到最前面。</summary>
    public static PopRequest OpenSettings(string? groupId) => new(groupId, default, RequestKind.Settings);

    public string Encode() => Kind switch
    {
        RequestKind.Exit => ExitText,
        RequestKind.Settings => $"{SettingsText}\t{GroupId}",
        RequestKind.CheckUpdate => CheckUpdateText,
        RequestKind.UpdateNow => UpdateNowText,
        RequestKind.CancelUpdate => CancelUpdateText,
        _ => string.Create(CultureInfo.InvariantCulture, $"{GroupText}\t{ClientStartedUtc.Ticks}\t{GroupId}"),
    };

    /// <summary>看不懂時回 null。</summary>
    public static PopRequest? Decode(string text)
    {
        switch (text)
        {
            case ExitText: return Exit;
            case CheckUpdateText: return CheckUpdate;
            case UpdateNowText: return UpdateNow;
            case CancelUpdateText: return CancelUpdate;
        }
        if (text.Split('\t', 2) is [SettingsText, var selected])
            return OpenSettings(selected.Length > 0 ? selected : null);
        return text.Split('\t', 3) is [GroupText, var ticks, { Length: > 0 } id]
            && long.TryParse(ticks, NumberStyles.None, CultureInfo.InvariantCulture, out var value)
            && value <= DateTime.MaxValue.Ticks
                ? Open(id, new DateTime(value, DateTimeKind.Utc))
                : null;
    }
}
