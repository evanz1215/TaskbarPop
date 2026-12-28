using System.Runtime.ExceptionServices;
using TaskbarPop.Core;
using TaskbarPop.Shell;

namespace TaskbarPop.Settings;

/// <summary>在背景重建群組的捷徑與圖示，開始功能表的捷徑也一起更新；設定捷徑的名稱也在這裡換。</summary>
internal sealed class ShortcutUpdater(SettingsFiles files)
{
    private readonly StaThread _thread = new("TaskbarPop 捷徑");
    private readonly Lock _lock = new();
    private Work? _next;
    private IReadOnlyList<PopGroup>? _groups;

    // 以下只在背景執行緒使用。
    private readonly HashSet<string> _removed = [];
    private readonly HashSet<string> _placed = [];
    private Exception? _failure;

    /// <param name="Pins">這次要放進開始功能表的群組。</param>
    private sealed record Work(IReadOnlyList<PopGroup> Groups, bool IconsChanged, IReadOnlyList<string> Pins);

    /// <summary>失敗時丟 IOException 或 UnauthorizedAccessException。</summary>
    /// <param name="groups">所有群組，還沒放 App 的也要在內。</param>
    /// <param name="pin">要釘選的群組，它的捷徑會放進開始功能表。</param>
    public Task Update(IReadOnlyList<PopGroup> groups, bool iconsChanged, string? pin = null)
    {
        // 連續改名時，還沒開始做的那一次直接換成最新的。
        lock (_lock)
        {
            IReadOnlyList<string> pins = pin is null ? [] : [pin];
            _groups = groups;
            _next = new Work(groups, iconsChanged || _next is { IconsChanged: true }, [.. _next?.Pins ?? [], .. pins]);
        }
        return _thread.Run(Rebuild);
    }

    /// <summary>
    /// 設定捷徑是其他語言的名稱時，改成目前的語言；使用者刪掉的不重新產生。例外除了和 Update 相同的，還有 COMException。
    /// </summary>
    /// <param name="groups">已經存檔的所有群組；設定檔有錯時是 null，這時不能動群組的捷徑。</param>
    public Task RenameSettings(IReadOnlyList<PopGroup>? groups)
    {
        lock (_lock)
            _groups = groups;
        return _thread.Run(() =>
        {
            try
            {
                return ShortcutWriter.RenameSettings(files.Shortcuts, files.Exe);
            }
            catch (IOException) when (Latest() is { } latest)
            {
                // 可能是舊版的群組捷徑占用了這個名稱，重建群組捷徑就會讓出來。不是的話，下面會再丟一次。
                Rebuild(new Work(latest, false, []));
                return ShortcutWriter.RenameSettings(files.Shortcuts, files.Exe);
            }
        });

        // 等待時可能又存了檔，用舊的重建會蓋掉後來的結果。
        IReadOnlyList<PopGroup>? Latest()
        {
            lock (_lock)
                return _groups;
        }
    }

    /// <summary>複製使用者選的圖片，回傳檔名；例外和 CustomIcons.Import 相同。Shell 的圖示要在 STA 執行緒讀。</summary>
    public Task<string> ImportIcon(string file) => _thread.Run(() => CustomIcons.Import(file));

    public Task<bool> HasShortcut(string groupId) => _thread.Run(() => ShortcutWriter.Exists(files.Shortcuts, groupId));

    /// <summary>沒有釘選成功：把上次 Update 新放進開始功能表的捷徑移除，原本就有的留著。例外和 Update 相同。</summary>
    public Task TakeBack(string groupId) => _thread.Run(() =>
    {
        if (!_placed.Remove(groupId))
            return false;
        _removed.Remove(groupId);
        ShortcutWriter.RemoveFromStartMenu(files.StartMenu!, groupId);
        return true;
    });

    /// <summary>等到已經排入的工作都做完，不丟例外；時間到了還沒做完時回 false。</summary>
    public bool Wait(TimeSpan timeout) => _thread.Run(() => true).Wait(timeout);

    private bool Rebuild()
    {
        Work work;
        lock (_lock)
        {
            if (_next is not { } next)
            {
                // 已經和上一次併在一起做完了，結果也相同。
                if (_failure is not null)
                    ExceptionDispatchInfo.Throw(_failure);
                return false;
            }
            (work, _next) = (next, null);
        }
        try
        {
            _failure = null;
            Rebuild(work);
            return true;
        }
        catch (Exception ex)
        {
            _failure = ex;
            throw;
        }
    }

    private void Rebuild(Work work)
    {
        _placed.ExceptWith(work.Pins);
        PopGroup[] empty = [.. work.Groups.Where(g => g.Items.Count == 0)];
        var shortcuts = ShortcutWriter.Rebuild(
            [.. work.Groups.Where(g => g.Items.Count > 0)], empty, files.Exe, files.Shortcuts, files.Icons);
        if (files.StartMenu is { } startMenu)
            UpdateStartMenu(startMenu, work, shortcuts, empty);
        if (work.IconsChanged)
            AppCatalog.RefreshIcons();
    }

    private void UpdateStartMenu(string folder, Work work, IReadOnlyDictionary<string, string> shortcuts, PopGroup[] empty)
    {
        var before = ShortcutWriter.GroupIds(folder);
        // 因為群組刪除而移除的先記著，復原群組時才補得回來。
        _removed.UnionWith(before.Except(work.Groups.Select(g => g.Id)));
        // 先記下來，中途失敗時才知道要收回哪些。
        _placed.UnionWith(work.Pins.Where(id => shortcuts.ContainsKey(id) && !before.Contains(id)));
        ShortcutWriter.UpdateStartMenu(folder, shortcuts, empty, files.Exe, files.Icons, [.. work.Pins, .. _removed]);
        _removed.ExceptWith(shortcuts.Keys);
    }
}
