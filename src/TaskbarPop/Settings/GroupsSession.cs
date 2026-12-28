using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Threading;
using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.Shell;
using TaskbarPop.UI;

namespace TaskbarPop.Settings;

/// <summary>畫面下方的提示。</summary>
/// <param name="Undo">按「復原」要做的事；沒有可以復原的動作時是 null。</param>
/// <param name="OffersFolder">按鈕改成打開捷徑資料夾。</param>
internal sealed record Notice(string Text, Action? Undo = null, bool OffersFolder = false);

/// <summary>
/// 群組頁的資料與操作：改動先留在記憶體，稍後存檔並重建捷徑；檔案在別處改過就重新載入。
/// 只能在 UI 執行緒使用。
/// </summary>
internal sealed class GroupsSession
{
    private static readonly TimeSpan SaveDelay = TimeSpan.FromMilliseconds(400);
    // --exit 最多等 5 秒。關閉前的存檔遇到檔案被占用時會先用掉約 1 秒，再等捷徑 3 秒，還留 1 秒讓程序結束。
    private static readonly TimeSpan ShortcutTimeout = TimeSpan.FromSeconds(3);
    // 等圖片複製的時間從上面的 3 秒裡扣。
    private static readonly TimeSpan IconTimeout = TimeSpan.FromSeconds(1);
    // Windows 說已經釘選後，工作列上的按鈕要過一下才會出現。
    private static readonly TimeSpan TaskbarDelay = TimeSpan.FromSeconds(5);
    // 釘選的登錄變動後或剛釘選成功時，工作列上的按鈕可能還沒更新，所以在這段時間內多查幾次。
    private static readonly TimeSpan FollowTime = TimeSpan.FromSeconds(2);
    private static readonly TimeSpan FollowInterval = TimeSpan.FromMilliseconds(300);
    // 歡迎畫面查不到釘選狀態時，不能讓使用者一直等。
    private static readonly TimeSpan SearchTimeout = TimeSpan.FromSeconds(5);

    private readonly SettingsFiles _files;
    private readonly Func<string, Task<PinState>> _findPin;
    private readonly ShortcutUpdater _shortcuts;
    private readonly PinRequest? _pinRequest;
    private readonly TimeProvider _clock;
    private readonly List<IconChange> _iconChanges = [];
    private TimeSpan _iconWait;
    private readonly DispatcherTimer _saveTimer = new() { Interval = SaveDelay };
    private readonly ITimer _nextCheck;
    private readonly ITimer _afterPinning;
    private GroupDocument? _document;
    private FileWatch? _watch;
    private ShortcutContent? _built;
    private bool _hasShortcut;
    private int _pinChecks;
    private string? _pinning;
    private bool _unpinning;
    private (string GroupId, long At)? _justPinned;
    private long? _followFrom;
    private bool _followed;
    private bool _closed;

    /// <param name="findPin">查群組有沒有釘選。</param>
    /// <param name="taskbar">沒有時當成 Windows 不支援由程式釘選。</param>
    /// <param name="isInForeground">設定視窗是不是在前景。</param>
    public GroupsSession(
        SettingsFiles files, Func<string, Task<PinState>> findPin,
        ITaskbarPin? taskbar = null, Func<bool>? isInForeground = null, TimeProvider? clock = null)
    {
        _files = files;
        _findPin = findPin;
        _shortcuts = new ShortcutUpdater(files);
        _clock = clock ?? TimeProvider.System;
        _pinRequest = taskbar is null ? null : new PinRequest(taskbar, isInForeground ?? (() => true), _clock);
        _saveTimer.Tick += (_, _) => SaveNow();
        var ui = Dispatcher.CurrentDispatcher;
        _nextCheck = PinTimer();
        _afterPinning = PinTimer();

        ITimer PinTimer() => _clock.CreateTimer(
            _ => ui.BeginInvoke(() => CheckPin(keepKnown: true)), null, Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan);
    }

    /// <summary>群組、項目或選擇變了，要重畫。改名不會通知，因為名稱欄正在使用。</summary>
    public event Action? Changed;

    /// <summary>只有圖示變了；各列都還在，不必重畫。</summary>
    public event Action? IconsChanged;

    /// <summary>釘選的狀態，或能不能改它，可能變了。</summary>
    public event Action? PinChanged;

    public event Action<Notice>? Noticed;

    /// <summary>照檔案的順序，還沒放 App 的也在內；設定檔有錯時是空的。</summary>
    public IReadOnlyList<PopGroup> Groups { get; private set; } = [];

    /// <summary>有任何一項時不能編輯。</summary>
    public IReadOnlyList<string> Errors => _document?.Errors ?? [];

    /// <summary>開啟檔案之前是想要選到的群組；沒有任何群組時是 null。</summary>
    public string? SelectedId { get; private set; }

    public PopGroup? Selected => Groups.FirstOrDefault(g => g.Id == SelectedId);

    /// <summary>選到的群組是否釘選在工作列上；還在查的時候也是不知道。</summary>
    public PinState Pin { get; private set; } = PinState.Unknown;

    /// <summary>Windows 能不能由程式請求釘選；不能時要請使用者自己從捷徑釘選。</summary>
    public bool CanRequestPin => _pinRequest is { IsSupported: true };

    /// <summary>釘選時不會跳出確認，直接改工作列。</summary>
    public bool PinsDirectly => _pinRequest is { IsDirect: true };

    /// <summary>可以由這裡請求釘選：除了 Windows 要支援，還要有開始功能表的位置。</summary>
    public bool CanPutOnTaskbar => CanRequestPin && _files.StartMenu is not null;

    /// <summary>選到的群組正在請 Windows 釘選。</summary>
    public bool IsPinning => !_unpinning && _pinning is not null && _pinning == SelectedId;

    /// <summary>現在能不能勾選或取消「顯示在工作列」。同時只能有一個請求，所以別組在請求時也不能。</summary>
    public bool CanChangePin =>
        CanPutOnTaskbar && _pinning is null && Pin != PinState.Unknown && Selected is { Items.Count: > 0 };

    /// <summary>捷徑已經做好，而且確定還沒釘選。</summary>
    public bool CanPin => Pin == PinState.NotPinned && _hasShortcut && Selected is { Items.Count: > 0 };

    public void Open()
    {
        _watch = new FileWatch(_files.Groups, CheckFile);
        Load();
        _built = ShortcutContent.Of(Groups);
        RenameSettingsShortcut(notify: false);
    }

    /// <summary>Texts.Current 剛換成別的語言、畫面也更新了：錯誤改用新的語言，再換設定捷徑的名稱。</summary>
    public void LanguageChanged()
    {
        if (_document is null || _closed)
            return;
        // 錯誤的文字在載入時就決定了。這時沒有可以編輯的東西，重新載入不會丟掉改動。
        if (Errors.Count > 0)
            Load();
        // 重建捷徑時不能用還沒存的名稱。沒有存成時原因已經通知了，內容也回到檔案的。
        SaveNow();
        RenameSettingsShortcut(notify: true);
    }

    /// <summary>歡迎畫面用：建立 groups.json 並開始做捷徑。空的清單也會建立檔案。</summary>
    /// <returns>Saved、ChangedElsewhere（已經有檔案，沒有動它，改成載入那一份）或 Failed。</returns>
    public SaveResult Create(IReadOnlyList<PopGroup> groups)
    {
        var content = Encoding.UTF8.GetBytes(DefaultGroups.FileContent(groups));
        var status = SaveStatus.Saved;
        try
        {
            SafeFile.RetryWhileBusy(() =>
            {
                SafeFile.Write(_files.Groups, content, overwrite: false);
                return true;
            });
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            if (!File.Exists(_files.Groups))
            {
                ErrorLog.Write(ex);
                return new SaveResult(SaveStatus.Failed, SafeFile.Reason(ex), ex);
            }
            status = SaveStatus.ChangedElsewhere;
        }
        Load();
        if (status == SaveStatus.Saved)
            UpdateShortcuts();
        else
            _built = ShortcutContent.Of(Groups);
        return new SaveResult(status);
    }

    /// <summary>不等正在進行的釘選請求，它的捷徑也留著：使用者之後仍然可能按「是」。</summary>
    public void Close()
    {
        _closed = true;
        _watch?.Dispose();
        _nextCheck.Dispose();
        _afterPinning.Dispose();
    }

    /// <summary>找不到這一組時維持原本的選擇。</summary>
    public void Select(string groupId)
    {
        if (_document is null)
        {
            SelectedId = groupId;
            return;
        }
        if (groupId != SelectedId && Groups.Any(g => g.Id == groupId))
            ChangeSelection(groupId);
    }

    public void AddGroup()
    {
        var name = Texts.Current.NewGroupName;
        var names = Groups.Select(g => g.Name).ToHashSet();
        var number = 1;
        while (names.Contains(NameFor(number)))
            number++;
        if (_document?.AddGroup(NameFor(number)) is not { } id)
            return;
        Edited();
        ChangeSelection(id);

        string NameFor(int number) => number == 1 ? name : $"{name} {number}";
    }

    public void RenameGroup(string name)
    {
        if (SelectedId is { } id && _document!.RenameGroup(id, name))
            Edited();
    }

    /// <summary>改完群組名稱、離開欄位後呼叫。</summary>
    public void GroupRenamed()
    {
        if (Pin == PinState.Pinned)
            Notify(Texts.Current.PinAgainToRename);
    }

    public void RemoveGroup()
    {
        if (Selected is not { } group || _document!.RemoveGroup(group.Id) is not { } removed)
            return;
        var text = Pin == PinState.Pinned ? Texts.Current.PinnedGroupDeleted(group.Name) : Texts.Current.GroupDeleted(group.Name);
        Edited();
        ChangeSelection(Groups.Count == 0 ? null : Groups[Math.Min(removed.Index, Groups.Count - 1)].Id);
        Notify(text, () =>
        {
            if (!_document!.RestoreGroup(removed))
                return;
            Edited();
            ChangeSelection(group.Id);
        });
    }

    public void AddApps(IReadOnlyList<PopItem> items)
    {
        if (SelectedId is { } id)
            ShowAdded(DroppedFiles.Add(_document!, id, items));
    }

    public void AddFiles(IReadOnlyList<string> paths)
    {
        if (Selected is { } group)
            AddFiles(group, paths);
    }

    /// <summary>加到指定的群組，不管現在選到哪一組；那一組已經不在時不加入並提示。</summary>
    public void AddFiles(PopGroup group, IReadOnlyList<string> paths)
    {
        if (Groups.Any(g => g.Id == group.Id))
            ShowAdded(DroppedFiles.Add(_document!, group.Id, paths));
        else
            Notify(Texts.Current.FilesNotAdded(group.Name));
    }

    public void RenameItem(int index, string name)
    {
        if (SelectedId is { } id && _document!.RenameItem(id, index, name))
            Edited();
    }

    /// <summary>設定要不要永遠以系統管理員身分啟動，沒有改到時回 false。</summary>
    public bool SetAdmin(int index, bool isAdmin)
    {
        if (SelectedId is not { } id || !_document!.SetAdmin(id, index, isAdmin))
            return false;
        Edited();
        return true;
    }

    /// <summary>
    /// 把群組或其中一個 App 的圖示換成使用者選的檔案。不能用時用 Noticed 通知，原本的圖示不變。
    /// 複製圖片時群組可能又改了，所以複製完再找一次位置；已經不在就不換。
    /// </summary>
    /// <param name="item">null 是換群組的圖示。</param>
    /// <param name="index">選檔案時 App 的位置。</param>
    public async Task ChangeIconAsync(PopGroup group, PopItem? item, int index, string file)
    {
        var change = new IconChange(group, item, index, _shortcuts.ImportIcon(file));
        _iconChanges.Add(change);
        try
        {
            await change.Icon;
        }
        // 圖片解碼與 Shell 的例外種類無法逐一列出。
        catch (Exception ex)
        {
            ErrorLog.Write(ex);
            if (_iconChanges.Remove(change) && !_closed)
                Notify(Texts.Current.IconNotChanged(Path.GetFileName(file)));
            return;
        }
        // 關閉視窗時已經先換好，或是後來按了恢復，就不在清單裡了。
        if (_iconChanges.Remove(change) && !_closed)
            SetIcon(group, item, index, change.Icon.Result);
    }

    /// <summary>關閉視窗前呼叫：還在複製的圖片最多等 1 秒，複製好就換上，之後再存檔。</summary>
    public void FinishIconChanges()
    {
        var started = _clock.GetTimestamp();
        foreach (var change in _iconChanges.ToList())
        {
            var left = IconTimeout - _clock.GetElapsedTime(started);
            // 沒有成功的由 ChangeIconAsync 記錄。
            if (Task.WaitAny([change.Icon], left > TimeSpan.Zero ? left : TimeSpan.Zero) < 0 || !change.Icon.IsCompletedSuccessfully)
                continue;
            _iconChanges.Remove(change);
            SetIcon(change.Group, change.Item, change.Index, change.Icon.Result);
        }
        _iconWait = _clock.GetElapsedTime(started);
    }

    /// <summary>恢復原本的圖示；參數和 ChangeIconAsync 相同。</summary>
    public void RestoreIcon(PopGroup group, PopItem? item, int index)
    {
        // 還在複製的圖片不能在恢復之後又換上。
        _iconChanges.RemoveAll(c => c.Group.Id == group.Id && (c.Item is null) == (item is null)
            && c.Item?.AppId == item?.AppId && c.Item?.Path == item?.Path);
        SetIcon(group, item, index, null);
    }

    /// <param name="Icon">複製好之後的檔名。</param>
    private sealed record IconChange(PopGroup Group, PopItem? Item, int Index, Task<string> Icon);

    private void SetIcon(PopGroup group, PopItem? item, int index, string? icon)
    {
        if (Find(group.Id) is not { } now)
            return;
        if (item is null)
        {
            if (!_document!.SetIcon(now.Id, icon))
                return;
        }
        else
        {
            // 手寫的設定檔可以有重複的 App，先看原本的位置。
            var at = Enumerable.Range(0, now.Items.Count).OrderBy(i => i != index)
                .Where(i => now.Items[i].AppId == item.AppId && now.Items[i].Path == item.Path)
                .Select(i => (int?)i).FirstOrDefault();
            if (at is not { } found || !_document!.SetIcon(now.Id, found, icon))
                return;
        }
        Edited();
        IconsChanged?.Invoke();
    }

    /// <param name="to">移動後的位置。</param>
    /// <returns>位置超出範圍或沒有移動時回 false。</returns>
    public bool MoveItem(int from, int to)
    {
        if (from == to || SelectedId is not { } id || !_document!.MoveItem(id, from, to))
            return false;
        Edited();
        Changed?.Invoke();
        return true;
    }

    public void RemoveItem(int index)
    {
        if (Selected is not { } group || _document!.RemoveItem(group.Id, index) is not { } removed)
            return;
        Edited();
        Changed?.Invoke();
        Notify(Texts.Current.AppRemoved(group.Items[index].Name), () =>
        {
            switch (_document!.RestoreItem(removed))
            {
                case AddResult.Added:
                    Edited();
                    ChangeSelection(group.Id);
                    break;
                // 移除後又加到滿，放不回去了。
                case AddResult.Full:
                    Notify(DroppedFiles.NotAdded(1));
                    break;
                case AddResult.AlreadyThere:
                    Notify(DroppedFiles.AlreadyThere);
                    break;
            }
        });
    }

    /// <summary>把還沒存的改動寫進檔案。改動沒有存成而被放棄時回 false，原因已經用 Noticed 通知。</summary>
    public bool SaveNow()
    {
        if (!Save(out var written))
            return false;
        if (written)
            UpdateShortcuts();
        return true;
    }

    private bool Save(out bool written)
    {
        _saveTimer.Stop();
        var result = _document?.Save() ?? new SaveResult(SaveStatus.Unchanged);
        written = result.Status == SaveStatus.Saved;
        switch (result.Status)
        {
            case SaveStatus.ChangedElsewhere:
                Load();
                Notify(Texts.Current.ChangedElsewhere);
                return false;
            case SaveStatus.Failed:
                ErrorLog.Write(result.Error!);
                Load();
                Notify(Texts.Current.NotSaved(result.Reason!));
                return false;
            default:
                return true;
        }
    }

    /// <summary>等捷徑重建完，關閉視窗前要呼叫。</summary>
    /// <returns>時間到了還沒做完時回 false。</returns>
    public bool WaitForShortcuts(TimeSpan? timeout = null) => _shortcuts.Wait(timeout ?? ShortcutTimeout - _iconWait);

    /// <summary>檔案的內容和載入時或自己上次存的不同時重新載入。</summary>
    public void CheckFile()
    {
        if (_document is null)
            return;
        byte[]? now;
        try
        {
            now = SafeFile.ReadOrNull(_files.Groups);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            _watch!.TryAgainLater();
            return;
        }
        if (_document.IsUpToDate(now))
            return;
        var editing = _saveTimer.IsEnabled;
        Load();
        if (editing)
            Notify(Texts.Current.ChangedElsewhere);
    }

    /// <summary>重新查選到的群組有沒有釘選。</summary>
    public void CheckPin() => CheckPin(keepKnown: false);

    /// <summary>工作列釘選的登錄剛變動：現在查一次，接下來 2 秒內再多查幾次。</summary>
    public void TaskbarChanged()
    {
        if (_closed)
            return;
        FollowTaskbar();
        CheckPin(keepKnown: true);
    }

    /// <summary>從現在起算 2 秒，每次查完都再排下一次。第一次由呼叫的人查。</summary>
    private void FollowTaskbar() => (_followFrom, _followed) = (_clock.GetTimestamp(), false);

    // 不因為結果變了就提前停：工作列可能短暫查不到按鈕，後面的查詢才能更正。
    private void PlanNextCheck()
    {
        // 第一次就查到逾時的話，時間已經過了，還是要再查一次。
        if (_followFrom is not { } from || (_followed && _clock.GetElapsedTime(from) >= FollowTime))
            return;
        _followed = true;
        _nextCheck.Change(FollowInterval, Timeout.InfiniteTimeSpan);
    }

    /// <param name="keepKnown">
    /// 查到不知道時維持原本的狀態。不是使用者的動作引起的查詢才用，勾選才不會無緣無故消失或停用。
    /// </param>
    private async void CheckPin(bool keepKnown)
    {
        // 計時器可能在關閉之前就排入了。
        if (_closed)
            return;
        var check = ++_pinChecks;
        // 這一次查完才排下一次，查得慢時結果才不會被下一次蓋掉。
        _nextCheck.Change(Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan);
        var started = _clock.GetTimestamp();
        var (pin, hasShortcut) = (PinState.Unknown, false);
        if (Selected is { } group)
        {
            var search = _findPin(group.Id);
            hasShortcut = await _shortcuts.HasShortcut(group.Id);
            pin = await search;
        }
        // 等待時又查了一次，例如選了別的群組，由那一次接著做。
        if (_closed || check != _pinChecks)
            return;
        PlanNextCheck();
        // 請求進行中查到的可能還是舊的，結束後會再查。
        if (IsPinning)
            return;
        if (pin == PinState.Pinned && _justPinned?.GroupId == SelectedId)
        {
            // 工作列已經更新，之後查到沒有釘選就是真的取消了。
            _justPinned = null;
            _afterPinning.Change(Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan);
        }
        else if (pin != PinState.Pinned && WasJustPinned(SelectedId, started))
        {
            pin = PinState.Pinned;
            // 也可能是使用者剛釘上就取消，等到可以相信工作列時再查一次。
            var left = TaskbarDelay - _clock.GetElapsedTime(_justPinned!.Value.At);
            _afterPinning.Change(left > TimeSpan.Zero ? left : TimeSpan.Zero, Timeout.InfiniteTimeSpan);
        }
        else if (pin == PinState.Unknown && keepKnown)
        {
            pin = Pin;
        }
        (Pin, _hasShortcut) = (pin, hasShortcut);
        PinChanged?.Invoke();
    }

    private bool WasJustPinned(string? groupId, long now) =>
        _justPinned is { } pinned && pinned.GroupId == groupId && _clock.GetElapsedTime(pinned.At, now) < TaskbarDelay;

    /// <summary>請 Windows 把選到的群組釘選到工作列，由使用者確認。結果反映在 Pin，沒有成功時用 Noticed 通知。</summary>
    // async void：意料外的例外會交給 DispatcherUnhandledException 記錄並顯示。
    public async void RequestPin()
    {
        if (!CanChangePin || Pin == PinState.Pinned || Selected is not { } group)
            return;
        await RequestPinAsync(group, static () => Texts.Current.NoAnswerFromWindows);
    }

    /// <summary>請 Windows 釘選一個群組，不管選到哪一組。沒有成功時用 Noticed 通知原因。同時只能有一個請求，由呼叫的人確認。</summary>
    /// <param name="noAnswer">使用者太久沒有回應時的提示。</param>
    /// <param name="pinnedLate">已經不等之後才釘選成功時呼叫。</param>
    /// <returns>有沒有釘選成功。</returns>
    public async Task<bool> RequestPinAsync(PopGroup group, Func<string> noAnswer, Action? pinnedLate = null)
    {
        _pinning = group.Id;
        PinChanged?.Invoke();
        try
        {
            return await PinAsync(group, noAnswer, pinnedLate);
        }
        finally
        {
            _pinning = null;
            if (!_closed)
            {
                PinChanged?.Invoke();
                CheckPin();
            }
        }
    }

    /// <summary>歡迎畫面用：查一個群組有沒有釘選。查到不知道就再查，超過 5 秒當成還沒有。</summary>
    public async Task<bool> IsPinnedAsync(string groupId)
    {
        var started = _clock.GetTimestamp();
        while (SearchTimeout - _clock.GetElapsedTime(started) is var left && left > TimeSpan.Zero && !_closed)
        {
            try
            {
                if (await _findPin(groupId).WaitAsync(left, _clock) is var pin and not PinState.Unknown)
                    return pin == PinState.Pinned;
            }
            catch (TimeoutException)
            {
                return false;
            }
            await Task.Delay(FollowInterval, _clock);
        }
        return false;
    }

    /// <summary>使用者取消勾選「顯示在工作列」時呼叫。Windows 沒有取消釘選的方法，或沒有成功時，說明怎麼自己取消。</summary>
    // async void：意料外的例外會交給 DispatcherUnhandledException 記錄並顯示。
    public async void Unpin()
    {
        if (_pinRequest is not { IsDirect: true })
        {
            Notify(Texts.Current.CannotUnpin);
            return;
        }
        if (!CanChangePin || SelectedId is not { } groupId)
            return;
        (_pinning, _unpinning) = (groupId, true);
        PinChanged?.Invoke();
        var unpinned = await _pinRequest.UnpinAsync(groupId);
        (_pinning, _unpinning) = (null, false);
        if (_closed)
            return;
        if (unpinned)
        {
            if (_justPinned?.GroupId == groupId)
                _justPinned = null;
            if (SelectedId == groupId)
                Pin = PinState.NotPinned;
            FollowTaskbar();
        }
        else
        {
            Notify(Texts.Current.NotUnpinned);
        }
        PinChanged?.Invoke();
        CheckPin();
    }

    private async Task<bool> PinAsync(PopGroup group, Func<string> noAnswer, Action? pinnedLate)
    {
        // 改動沒有存成或捷徑沒有做好時，原因已經通知了。
        if (!Save(out _))
            return false;
        if (!await RebuildShortcuts(group.Id))
        {
            await TakeBackShortcut(group.Id);
            return false;
        }
        // 等待時可能又選了別的群組、改了名稱或刪除這一組，所以都用 id 找現在的內容。設定檔暫時有錯時還不算刪除。
        var (answer, late) = await _pinRequest!.AskAsync(group.Id, () => !_closed && (Errors.Count > 0 || Find(group.Id) is not null));
        if (_closed)
            return answer == PinAnswer.Pinned;
        switch (answer)
        {
            case PinAnswer.Pinned:
                MarkPinned(group.Id);
                break;
            case PinAnswer.NotPinned:
                await TakeBackShortcut(group.Id);
                if (CurrentName() is { } name)
                    NotifyNotPinned(name, () => Texts.Current.NotPinned(name));
                break;
            case PinAnswer.NoAnswer:
                WaitForLateAnswer(group.Id, late!, pinnedLate);
                if (CurrentName() is { } waiting)
                    NotifyNotPinned(waiting, noAnswer);
                break;
        }
        return answer == PinAnswer.Pinned;

        string? CurrentName() => Find(group.Id)?.Name ?? (Errors.Count > 0 ? group.Name : null);
    }

    private PopGroup? Find(string groupId) => Groups.FirstOrDefault(g => g.Id == groupId);

    // 工作列更新較慢，先當成已經釘選。呼叫的人接著要查一次。
    private void MarkPinned(string groupId)
    {
        _justPinned = (groupId, _clock.GetTimestamp());
        FollowTaskbar();
        if (SelectedId == groupId)
            Pin = PinState.Pinned;
    }

    private async void WaitForLateAnswer(string groupId, Task<bool> request, Action? pinnedLate)
    {
        var pinned = false;
        try
        {
            pinned = await request;
        }
        // COM 的 HRESULT 會被轉成各種例外型別。已經不等了，只要記下來。
        catch (Exception ex)
        {
            ErrorLog.Write(ex);
        }
        if (_closed)
            return;
        if (pinned)
        {
            MarkPinned(groupId);
            pinnedLate?.Invoke();
        }
        PinChanged?.Invoke();
        CheckPin();
    }

    private async Task TakeBackShortcut(string groupId)
    {
        try
        {
            await _shortcuts.TakeBack(groupId);
        }
        // 要通知的是沒有釘選，多留一個捷徑不影響使用。
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            ErrorLog.Write(ex);
        }
    }

    private void Load()
    {
        _saveTimer.Stop();
        _document = GroupDocument.Load(_files.Groups);
        if (_document.ReadError is { } problem)
        {
            ErrorLog.Write(problem);
            _watch!.TryAgainLater();
        }
        Groups = _document.Groups;
        // 設定檔暫時有錯時先記著，修好後才會回到同一組。
        if (Errors.Count == 0 && Selected is null)
            SelectedId = Groups.Count > 0 ? Groups[0].Id : null;
        Changed?.Invoke();
        CheckPin();
    }

    private void Edited()
    {
        Groups = _document!.Groups;
        _saveTimer.Stop();
        _saveTimer.Start();
    }

    private void ChangeSelection(string? groupId)
    {
        SelectedId = groupId;
        // 查到之前不能沿用上一組的結果。
        Pin = PinState.Unknown;
        Changed?.Invoke();
        PinChanged?.Invoke();
        CheckPin();
    }

    private void ShowAdded(string? message)
    {
        Edited();
        Changed?.Invoke();
        if (message is not null)
            Notify(message);
    }

    // async void：意料外的例外會交給 DispatcherUnhandledException 記錄並顯示。
    private async void UpdateShortcuts()
    {
        if (ShortcutContent.Of(Groups) == _built)
            return;
        await RebuildShortcuts();
        CheckPin();
    }

    /// <param name="pin">要釘選的群組，它的捷徑也會放進開始功能表。</param>
    /// <returns>失敗時回 false，原因已經用 Noticed 通知。</returns>
    private async Task<bool> RebuildShortcuts(string? pin = null)
    {
        var wanted = ShortcutContent.Of(Groups);
        var iconsChanged = wanted.Icons != _built?.Icons;
        _built = wanted;
        try
        {
            await _shortcuts.Update(Groups, iconsChanged, pin);
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            // 下次存檔再試一次。
            _built = null;
            ErrorLog.Write(ex);
            Notify(Texts.Current.ShortcutsNotUpdated(SafeFile.Reason(ex)));
            return false;
        }
    }

    /// <param name="notify">失敗時要不要提示；打開視窗時的那一次只寫進記錄檔。</param>
    // async void：意料外的例外會交給 DispatcherUnhandledException 記錄並顯示。
    private async void RenameSettingsShortcut(bool notify)
    {
        try
        {
            await _shortcuts.RenameSettings(Errors.Count == 0 ? Groups : null);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or COMException)
        {
            ErrorLog.Write(ex);
            if (notify)
                Notify(Texts.Current.ShortcutsNotUpdated(SafeFile.Reason(ex)));
        }
    }

    /// <summary>直接改工作列的做法沒有確認可以等，只能請使用者自己從捷徑釘選。</summary>
    private void NotifyNotPinned(string name, Func<string> otherwise) => Noticed?.Invoke(PinsDirectly
        ? new Notice(Texts.Current.NotPinnedOpenFolder(name), OffersFolder: true)
        : new Notice(otherwise()));

    private void Notify(string text, Action? undo = null) => Noticed?.Invoke(new Notice(text, undo));

    /// <summary>會影響捷徑與群組圖示的內容：群組名稱、前四個 App 與自訂的圖示。空群組的捷徑只會留著或刪掉，所以只看 id。</summary>
    private sealed record ShortcutContent(string Names, string Icons, string Empty)
    {
        public static ShortcutContent Of(IReadOnlyList<PopGroup> groups)
        {
            var used = groups.Where(g => g.Items.Count > 0).ToList();
            return new ShortcutContent(
                string.Join('\n', used.Select(g => $"{g.Id}\t{g.Name}")),
                string.Join('\n', used.Select(g => $"{g.Id}\t{g.Icon}\t{string.Join('\t', g.Items.Take(4).Select(i => $"{i.AppId ?? i.Path}\t{i.Icon}"))}")),
                string.Join('\n', groups.Where(g => g.Items.Count == 0).Select(g => g.Id)));
        }
    }
}
