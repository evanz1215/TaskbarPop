namespace TaskbarPop.Core;

/// <summary>記住讀過的 groups.json，檔案有變才重新讀取。</summary>
internal sealed class GroupStore(string path)
{
    private (DateTime Written, long Length)? _stamp;
    private Func<GroupConfig> _read = () => new GroupConfig([], []);
    private bool _hasUnshownErrors;

    /// <summary>裡面的錯誤是讀檔當時的語言，要顯示時用 TakeErrors 或 NotFound。</summary>
    public GroupConfig Config { get; private set; } = new([], []);

    /// <summary>回傳有沒有重新讀取。</summary>
    public bool Refresh()
    {
        var file = new FileInfo(path);
        (DateTime, long)? stamp = file.Exists ? (file.LastWriteTimeUtc, file.Length) : null;
        if (stamp is not null && stamp == _stamp)
            return false;
        _read = GroupConfigLoader.Read(path);
        Config = _read();
        _hasUnshownErrors = Config.Errors.Count > 0;
        // 有錯而且一個群組都沒讀到時，可能只是編輯器剛好鎖住檔案，下次再讀一遍。
        var usable = Config.Errors.Count == 0 || Config.Groups.Count > 0 || Config.EmptyGroups.Count > 0;
        _stamp = usable ? stamp : null;
        return true;
    }

    /// <summary>還沒顯示過的錯誤，用現在的語言。同一份設定檔只會拿到一次，換了語言也一樣；沒有時回 null。</summary>
    public string? TakeErrors()
    {
        if (!_hasUnshownErrors)
            return null;
        _hasUnshownErrors = false;
        Texts.Reload();
        return string.Join("\n", _read().Errors);
    }

    /// <summary>找不到群組時的訊息，連同設定檔的錯誤一起說明，所以也算顯示過了。</summary>
    public string NotFound(string groupId)
    {
        _hasUnshownErrors = false;
        return string.Join("\n", [Texts.Reload().GroupNotFound(groupId), .. _read().Errors]);
    }
}
