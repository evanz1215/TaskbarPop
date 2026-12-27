using System.Globalization;

namespace TaskbarPop.Host;

internal enum RequestKind { Group, Settings, Exit }

/// <summary>送給常駐程式或設定視窗的要求。</summary>
/// <param name="GroupId">要展開的群組，或要在設定視窗選到的群組；沒有指定時是 null。</param>
/// <param name="ClientStartedUtc">使用者點擊後程序建立的時間，用來量反應時間；只有展開群組時才有。</param>
internal sealed record PopRequest(string? GroupId, DateTime ClientStartedUtc, RequestKind Kind = RequestKind.Group)
{
    private const string ExitText = "exit";
    private const string GroupText = "group";
    private const string SettingsText = "settings";

    public static readonly PopRequest Exit = new(null, default, RequestKind.Exit);

    public static PopRequest Open(string groupId, DateTime clientStartedUtc) => new(groupId, clientStartedUtc);

    /// <summary>打開設定視窗；已經開著時帶到最前面。</summary>
    public static PopRequest OpenSettings(string? groupId) => new(groupId, default, RequestKind.Settings);

    public string Encode() => Kind switch
    {
        RequestKind.Exit => ExitText,
        RequestKind.Settings => $"{SettingsText}\t{GroupId}",
        _ => string.Create(CultureInfo.InvariantCulture, $"{GroupText}\t{ClientStartedUtc.Ticks}\t{GroupId}"),
    };

    /// <summary>看不懂時回 null。</summary>
    public static PopRequest? Decode(string text)
    {
        if (text == ExitText)
            return Exit;
        if (text.Split('\t', 2) is [SettingsText, var selected])
            return OpenSettings(selected.Length > 0 ? selected : null);
        return text.Split('\t', 3) is [GroupText, var ticks, { Length: > 0 } id]
            && long.TryParse(ticks, NumberStyles.None, CultureInfo.InvariantCulture, out var value)
            && value <= DateTime.MaxValue.Ticks
                ? Open(id, new DateTime(value, DateTimeKind.Utc))
                : null;
    }
}
