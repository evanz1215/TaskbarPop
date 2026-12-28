using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using TaskbarPop.Core;
using TaskbarPop.Settings;
using TaskbarPop.Shell;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

/// <summary>勾選「顯示在工作列」。開始功能表是暫存資料夾，釘選元件是假的。</summary>
// 失敗會寫 error.log。
[Collection(AppPaths.HomeVariable)]
public sealed class PinTests : IDisposable
{
    private const string Groups = """
        {
          "groups": [
            { "id": "dev", "name": "開發", "items": [ { "name": "A", "path": "D:\\x\\a.exe" } ] },
            { "id": "chat", "name": "通訊", "items": [ { "name": "B", "path": "D:\\x\\b.exe" } ] },
            { "id": "empty", "name": "空的", "items": [] }
          ]
        }
        """;

    private const string NoAnswer = "Windows 還沒有回應。按「是」之後，勾選會自動更新。";

    private static readonly TimeSpan Second = TimeSpan.FromSeconds(1);

    private readonly TempFolder _temp = new();
    private readonly TestHome _home;
    private readonly SettingsFiles _files;
    private readonly FakePin _taskbar = new();
    private readonly FakeClock _clock = new();
    private readonly List<Notice> _notices = [];
    private readonly List<(string Group, long At)> _searched = [];
    private readonly Dictionary<string, PinState> _foundFor = [];
    private PinState _found = PinState.NotPinned;
    private TimeSpan _searchTime;
    private bool _inForeground = true;
    private int _searchedBefore;
    private long _changedAt;

    public PinTests()
    {
        _home = new TestHome(_temp);
        _files = new SettingsFiles(
            _temp.File("groups.json"), _temp.File("settings.json"), _temp.File("shortcuts"), _temp.File("icons"), _temp.File("TaskbarPop.exe"),
            _temp.File("start"));
        File.WriteAllText(_files.Exe, "");
        File.WriteAllText(_files.Groups, Groups);
    }

    public void Dispose()
    {
        _home.Dispose();
        _temp.Dispose();
    }

    /// <summary>結果是開始查的那一刻的，過了 _searchTime 才回來。</summary>
    private async Task<PinState> Search(string groupId)
    {
        _searched.Add((groupId, _clock.GetTimestamp()));
        var found = _foundFor.GetValueOrDefault(groupId, _found);
        if (_searchTime > TimeSpan.Zero)
            await Task.Delay(_searchTime, _clock);
        return found;
    }

    private static string NotPinnedNotice(string name) =>
        $"「{name}」沒有釘選。Windows 沒有跳出確認的話，請確定通知已開啟，或重新開機後再試。";

    private void Run(Action<GroupsSession, GroupsPage> test, SettingsFiles? files = null, FakePin? taskbar = null) => Ui.Run(() =>
    {
        files ??= _files;
        var session = new GroupsSession(files, Search, taskbar ?? _taskbar, () => _inForeground, _clock);
        session.Noticed += _notices.Add;
        session.Open();
        var page = new GroupsPage(session, files, new AppIcons(new StaThread("測試")), new LiveTexts());
        Ui.Until(() => session.Pin == _found, "查釘選狀態");
        try { test(session, page); }
        finally
        {
            Rebuilt(session);
            session.Close();
        }
    });

    private static void Rebuilt(GroupsSession session)
    {
        Assert.True(session.WaitForShortcuts(TimeSpan.FromSeconds(60)), "捷徑沒有做完");
        Ui.Settle();
    }

    private static CheckBox Box(GroupsPage page) => (CheckBox)page.FindName("PinBox");

    private static bool ShowsWaiting(GroupsPage page) => ((TextBlock)page.FindName("PinWaiting")).Visibility == Visibility.Visible;

    /// <summary>勾選並等到請求發出。</summary>
    private void Ask(GroupsPage page)
    {
        Assert.True(Box(page).IsEnabled);
        var before = _taskbar.Requested.Count;
        Box(page).IsChecked = true;
        Ui.Until(() => _taskbar.Requested.Count > before, "發出請求");
        Ui.Settle();
    }

    private void Answer(bool pinned, GroupsPage page)
    {
        _taskbar.Answers[^1].SetResult(pinned);
        Ui.Until(() => !ShowsWaiting(page) && _taskbar.AppIds[^1] == "TaskbarPop.Settings", "請求結束");
        Ui.Settle();
    }

    private string[] StartMenu() => Directory.Exists(_files.StartMenu)
        ? [.. Directory.GetFiles(_files.StartMenu).Select(p => Path.GetFileName(p)).Order(StringComparer.Ordinal)]
        : [];

    private void PutInStartMenu(string id, string name) => Sta.Run(() =>
    {
        Directory.CreateDirectory(_files.StartMenu!);
        ShortcutWriter.Write(Path.Combine(_files.StartMenu!, $"{name}.lnk"), id, _files.Exe, "");
    });

    private string[] Texts => [.. _notices.Select(n => n.Text)];

    [Fact]
    public void Ticking_puts_the_shortcut_in_the_start_menu_and_asks_windows() => Run((session, page) =>
    {
        Assert.False(Box(page).IsChecked);
        Ask(page);

        Assert.Equal(["TaskbarPop.Group.dev"], _taskbar.Requested);
        Assert.True(ShowsWaiting(page));
        Assert.False(Box(page).IsEnabled);
        Answer(true, page);

        Assert.Equal(["開發.lnk"], StartMenu());
        Sta.Run(() =>
        {
            var link = ShortcutWriter.Read(Path.Combine(_files.StartMenu!, "開發.lnk"));
            Assert.Equal(new ShortcutInfo(_files.Exe, "--group dev", _temp.Path, Path.Combine(_files.Icons, "dev.ico"), 0, "TaskbarPop.Group.dev"), link);
            Assert.Equal(ShortcutWriter.Read(Path.Combine(_files.Shortcuts, "開發.lnk")), link);
        });
        Assert.True(Box(page).IsChecked);
        Assert.True(Box(page).IsEnabled);
        Assert.False(ShowsWaiting(page));
        Assert.Equal(["TaskbarPop.Group.dev", "TaskbarPop.Settings"], _taskbar.AppIds);
        Assert.Empty(_notices);
    });

    [Theory]
    [InlineData((int)PinState.NotPinned)]
    [InlineData((int)PinState.Unknown)]
    public void Taskbar_that_lags_behind_is_not_believed_for_five_seconds(int found) => Run((session, page) =>
    {
        Ask(page);
        _found = (PinState)found;
        Answer(true, page);
        Assert.True(Box(page).IsChecked);

        _clock.Advance(TimeSpan.FromSeconds(4.9));
        session.CheckPin();
        Rebuilt(session);
        Assert.Equal(PinState.Pinned, session.Pin);
        Assert.True(Box(page).IsChecked);

        _clock.Advance(TimeSpan.FromSeconds(0.1));
        session.CheckPin();
        Ui.Until(() => session.Pin == _found, "5 秒後照查到的");
        Assert.False(Box(page).IsChecked);
    });

    /// <summary>通知工作列有變動，會馬上查一次。查詢不花時間時，回來時已經有結果。</summary>
    private void TaskbarChanges(GroupsSession session)
    {
        (_searchedBefore, _changedAt) = (_searched.Count, _clock.GetTimestamp());
        session.TaskbarChanged();
        Assert.Equal([0], Searches);
        Rebuilt(session);
    }

    /// <summary>TaskbarChanges 之後每次查詢開始的時間，從那次通知起算的毫秒。</summary>
    private int[] Searches => [.. _searched.Skip(_searchedBefore).Select(s => (int)((s.At - _changedAt) / TimeSpan.TicksPerMillisecond))];

    /// <summary>時間每次前進 100ms，每一步都等到查詢的結果更新了才繼續。</summary>
    private void Pass(GroupsSession session, double seconds)
    {
        for (var steps = (int)Math.Round(seconds * 10); steps > 0; steps--)
        {
            _clock.Advance(TimeSpan.FromMilliseconds(100));
            Rebuilt(session);
        }
    }

    private static void AssertShows(PinState pin, GroupsSession session, GroupsPage page)
    {
        Assert.Equal(pin, session.Pin);
        Assert.Equal(pin == PinState.Pinned, Box(page).IsChecked);
        Assert.True(Box(page).IsEnabled);
    }

    [Fact]
    public void Group_unpinned_after_its_button_was_seen_unticks_without_waiting_five_seconds() => Run((session, page) =>
    {
        Ask(page);
        _found = PinState.Pinned;
        Answer(true, page);
        Pass(session, 2.5);
        AssertShows(PinState.Pinned, session, page);

        _found = PinState.NotPinned;
        TaskbarChanges(session);
        Pass(session, 0.5);

        AssertShows(PinState.NotPinned, session, page);
    });

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void Button_that_appears_after_pinning_is_noticed_without_a_taskbar_change(bool late) => Run((session, page) =>
    {
        Ask(page);
        if (late)
        {
            _clock.Advance(60 * Second);
            Ui.Until(() => Box(page).IsEnabled, "不再等");
            Rebuilt(session);
            AssertShows(PinState.NotPinned, session, page);
            _taskbar.Answers[0].SetResult(true);
            Ui.Until(() => Box(page).IsChecked == true, "晚到的成功");
            Rebuilt(session);
        }
        else
        {
            Answer(true, page);
            Rebuilt(session);
        }
        Pass(session, 0.6);
        AssertShows(PinState.Pinned, session, page);
        _found = PinState.Pinned;
        Pass(session, 1.9);
        AssertShows(PinState.Pinned, session, page);

        _found = PinState.NotPinned;
        TaskbarChanges(session);
        Pass(session, 0.5);

        AssertShows(PinState.NotPinned, session, page);
    });

    [Fact]
    public void Group_unpinned_before_its_button_was_seen_unticks_by_itself_after_five_seconds() => Run((session, page) =>
    {
        Ask(page);
        Answer(true, page);
        Rebuilt(session);
        Pass(session, 2.5);
        TaskbarChanges(session);
        Pass(session, 2.4);
        AssertShows(PinState.Pinned, session, page);
        var before = _searched.Count;

        Pass(session, 0.1);

        Assert.Equal(before + 1, _searched.Count);
        AssertShows(PinState.NotPinned, session, page);
        Pass(session, 10);
        Assert.Equal(before + 1, _searched.Count);
    });

    [Fact]
    public void Group_stays_ticked_when_nothing_is_known_five_seconds_after_pinning() => Run((session, page) =>
    {
        Ask(page);
        _found = PinState.Unknown;
        Answer(true, page);
        Rebuilt(session);
        Pass(session, 4.9);
        var before = _searched.Count;

        Pass(session, 0.1);

        Assert.Equal(before + 1, _searched.Count);
        AssertShows(PinState.Pinned, session, page);
    });

    [Theory]
    [InlineData((int)PinState.Pinned)]
    [InlineData((int)PinState.Unknown)]
    public void Taskbar_that_updates_after_the_change_is_shown_soon(int known)
    {
        _found = (PinState)known;
        Run((session, page) =>
        {
            Rebuilt(session);
            _found = PinState.Pinned;
            TaskbarChanges(session);
            Pass(session, 0.6);
            AssertShows(PinState.Pinned, session, page);

            _found = PinState.NotPinned;
            Pass(session, 0.3);

            AssertShows(PinState.NotPinned, session, page);
        });
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Taskbar_change_is_followed_for_two_seconds_and_no_longer(bool changes)
    {
        _found = PinState.Pinned;
        Run((session, page) =>
        {
            TaskbarChanges(session);
            Pass(session, 0.5);
            if (changes)
                _found = PinState.NotPinned;
            Pass(session, 1.6);
            Assert.Equal([0, 300, 600, 900, 1200, 1500, 1800, 2100], Searches);

            Pass(session, 10);

            Assert.Equal(8, Searches.Length);
            AssertShows(_found, session, page);
        });
    }

    [Fact]
    public void Slow_search_is_not_thrown_away_by_the_next_one()
    {
        _found = PinState.Pinned;
        Run((session, page) =>
        {
            Rebuilt(session);
            _found = PinState.NotPinned;
            _searchTime = TimeSpan.FromMilliseconds(500);
            TaskbarChanges(session);
            Pass(session, 0.4);
            AssertShows(PinState.Pinned, session, page);

            Pass(session, 0.1);
            Assert.Equal([0], Searches);
            AssertShows(PinState.NotPinned, session, page);

            Pass(session, 10);
            Assert.Equal([0, 800, 1600], Searches);
        });
    }

    [Fact]
    public void Search_that_times_out_is_followed_by_one_more()
    {
        _found = PinState.Pinned;
        Run((session, page) =>
        {
            Rebuilt(session);
            _found = PinState.Unknown;
            _searchTime = TimeSpan.FromSeconds(2.1);
            TaskbarChanges(session);
            (_found, _searchTime) = (PinState.NotPinned, TimeSpan.Zero);
            Pass(session, 2.3);
            AssertShows(PinState.Pinned, session, page);

            Pass(session, 0.1);
            AssertShows(PinState.NotPinned, session, page);
            Pass(session, 10);
            Assert.Equal([0, 2400], Searches);
        });
    }

    [Fact]
    public void Group_selected_after_a_taskbar_change_is_followed_instead() => Run((session, page) =>
    {
        TaskbarChanges(session);
        Pass(session, 0.5);
        session.Select("chat");
        Rebuilt(session);
        AssertShows(PinState.NotPinned, session, page);

        _foundFor["chat"] = PinState.Pinned;
        Pass(session, 0.3);
        AssertShows(PinState.Pinned, session, page);
        Pass(session, 10);

        Assert.Equal([0, 300, 500, 800, 1100, 1400, 1700, 2000], Searches);
        Assert.Equal(["dev", "dev", "chat", "chat", "chat", "chat", "chat", "chat"], _searched.Skip(_searchedBefore).Select(s => s.Group));
        session.Select("dev");
        Rebuilt(session);
        AssertShows(PinState.NotPinned, session, page);
    });

    [Fact]
    public void Button_that_is_missing_for_a_moment_is_ticked_again()
    {
        _found = PinState.Pinned;
        Run((session, page) =>
        {
            TaskbarChanges(session);
            _found = PinState.NotPinned;
            Pass(session, 0.3);
            AssertShows(PinState.NotPinned, session, page);

            _found = PinState.Pinned;
            Pass(session, 0.3);
            AssertShows(PinState.Pinned, session, page);
            Pass(session, 10);
            AssertShows(PinState.Pinned, session, page);
        });
    }

    [Fact]
    public void Another_taskbar_change_starts_the_two_seconds_again() => Run((session, _) =>
    {
        TaskbarChanges(session);
        Pass(session, 1);
        session.TaskbarChanged();
        Rebuilt(session);
        Pass(session, 12);

        Assert.Equal([0, 300, 600, 900, 1000, 1300, 1600, 1900, 2200, 2500, 2800, 3100], Searches);
    });

    // 最後一個是有查詢還沒回來時又查一次。
    [Theory]
    [InlineData(0, 0.3, new[] { 0, 300, 300, 600, 900, 1200, 1500, 1800, 2100 })]
    [InlineData(200, 0.3, new[] { 0, 300, 800, 1300, 1800 })]
    [InlineData(200, 0.1, new[] { 0, 100, 600, 1100, 1600, 2100 })]
    public void Search_from_elsewhere_does_not_start_a_second_round(int searchTime, double after, int[] searches) => Run((session, _) =>
    {
        Rebuilt(session);
        _searchTime = TimeSpan.FromMilliseconds(searchTime);
        TaskbarChanges(session);
        Pass(session, after);
        session.CheckPin();
        Rebuilt(session);
        Pass(session, 12);

        Assert.Equal(searches, Searches);
    });

    [Theory]
    [InlineData((int)PinState.Pinned, (int)PinState.NotPinned)]
    [InlineData((int)PinState.NotPinned, (int)PinState.Pinned)]
    public void Taskbar_change_that_finds_nothing_keeps_what_was_known(int known, int later)
    {
        _found = (PinState)known;
        Run((session, page) =>
        {
            Rebuilt(session);
            _found = PinState.Unknown;
            TaskbarChanges(session);
            AssertShows((PinState)known, session, page);
            Pass(session, 12);
            Assert.Equal(8, Searches.Length);
            AssertShows((PinState)known, session, page);

            // 下一次變動：第一次還是不知道，之後才查到。
            TaskbarChanges(session);
            AssertShows((PinState)known, session, page);
            _found = (PinState)later;
            Pass(session, 0.3);
            AssertShows((PinState)later, session, page);
        });
    }

    [Fact]
    public void Taskbar_change_during_a_request_keeps_waiting() => Run((session, page) =>
    {
        Ask(page);
        TaskbarChanges(session);
        AssertWaiting();
        for (var step = 0; step < 30; step++)
        {
            Pass(session, 0.1);
            AssertWaiting();
        }
        Assert.Equal([0, 300, 600, 900, 1200, 1500, 1800, 2100], Searches);

        _found = PinState.Pinned;
        Answer(true, page);
        AssertShows(PinState.Pinned, session, page);

        void AssertWaiting()
        {
            Assert.True(ShowsWaiting(page));
            Assert.True(Box(page).IsChecked);
            Assert.False(Box(page).IsEnabled);
        }
    });

    [Fact]
    public void Nothing_is_searched_after_closing() => Run((session, page) =>
    {
        Ask(page);
        Answer(true, page);
        Rebuilt(session);
        // 5 秒的補查和密集補查都還沒做完。
        TaskbarChanges(session);
        Pass(session, 0.5);
        Assert.Equal([0, 300], Searches);
        var changes = 0;
        session.PinChanged += () => changes++;

        session.Close();
        Pass(session, 10);
        session.TaskbarChanged();
        Rebuilt(session);

        Assert.Equal([0, 300], Searches);
        Assert.Equal(0, changes);
        Assert.True(Box(page).IsChecked);
    });

    [Fact]
    public void Search_that_ends_after_closing_changes_nothing()
    {
        var search = new TaskCompletionSource<PinState>();
        Ui.Run(() =>
        {
            var results = new Queue<Task<PinState>>([Task.FromResult(PinState.Pinned), search.Task]);
            var session = new GroupsSession(_files, _ => results.Dequeue(), _taskbar, () => true, _clock);
            session.Open();
            Ui.Until(() => session.Pin == PinState.Pinned, "查釘選狀態");
            var changes = 0;
            session.PinChanged += () => changes++;
            session.TaskbarChanged();
            Assert.Empty(results);

            session.Close();
            search.SetResult(PinState.NotPinned);
            Rebuilt(session);

            Assert.Equal(PinState.Pinned, session.Pin);
            Assert.Equal(0, changes);
        });
    }

    public enum Problem { Refused, Error, NeverAllowed, NotInForeground }

    [Theory]
    [InlineData(Problem.Refused, false)]
    [InlineData(Problem.Refused, true)]
    [InlineData(Problem.Error, false)]
    [InlineData(Problem.Error, true)]
    [InlineData(Problem.NeverAllowed, false)]
    [InlineData(Problem.NeverAllowed, true)]
    [InlineData(Problem.NotInForeground, false)]
    public void Failure_unticks_and_takes_back_only_a_new_shortcut(Problem problem, bool wasThere)
    {
        if (wasThere)
            PutInStartMenu("dev", "開發");
        PutInStartMenu("chat", "通訊");
        Run((session, page) =>
        {
            _taskbar.IsAllowed = problem != Problem.NeverAllowed;
            _inForeground = problem != Problem.NotInForeground;
            _taskbar.Failure = problem == Problem.Error ? new COMException("壞了") : null;
            if (problem is Problem.Refused or Problem.Error)
            {
                Ask(page);
                if (problem == Problem.Refused)
                    _taskbar.Answers[0].SetResult(false);
            }
            else
            {
                Box(page).IsChecked = true;
                Ui.Until(() => _taskbar.AppIds.Count == 1, "開始等 Windows 允許");
                _clock.Advance(TimeSpan.FromSeconds(14.9));
                Assert.True(ShowsWaiting(page));
                Assert.Empty(_notices);
                Assert.Contains("開發.lnk", StartMenu());
                _clock.Advance(TimeSpan.FromSeconds(0.2));
                Assert.Empty(_taskbar.Requested);
            }
            Ui.Until(() => _notices.Count > 0, "失敗的提示");
            Ui.Until(() => Box(page).IsEnabled, "可以再試");

            Assert.Equal([NotPinnedNotice("開發")], Texts);
            Assert.False(Box(page).IsChecked);
            Assert.False(ShowsWaiting(page));
            Assert.Equal(wasThere ? new[] { "通訊.lnk", "開發.lnk" }.Order(StringComparer.Ordinal) : ["通訊.lnk"], StartMenu());
            Assert.Equal(["TaskbarPop.Group.dev", "TaskbarPop.Settings"], _taskbar.AppIds);
        });
    }

    [Fact]
    public void Request_waits_until_windows_allows_it() => Run((_, page) =>
    {
        _taskbar.IsAllowed = false;
        Box(page).IsChecked = true;
        Ui.Until(() => _taskbar.AppIds.Count == 1, "開始等 Windows 允許");
        _clock.Advance(10 * Second);
        Assert.Empty(_taskbar.Requested);

        _taskbar.IsAllowed = true;
        _clock.Advance(TimeSpan.FromMilliseconds(100));

        Assert.Equal(["TaskbarPop.Group.dev"], _taskbar.Requested);
        Answer(true, page);
        Assert.True(Box(page).IsChecked);
    });

    [Fact]
    public void Start_menu_folder_that_is_empty_again_is_removed() => Run((_, page) =>
    {
        Ask(page);
        Assert.True(Directory.Exists(_files.StartMenu));

        Answer(false, page);

        Assert.False(Directory.Exists(_files.StartMenu));
    });

    [Fact]
    public void Only_one_request_at_a_time() => Run((session, page) =>
    {
        Ask(page);

        session.RequestPin();
        Box(page).IsChecked = false;
        Box(page).IsChecked = true;
        session.Select("chat");
        session.RequestPin();
        Rebuilt(session);

        Assert.Single(_taskbar.Requested);
        Answer(true, page);
    });

    [Fact]
    public void Ticking_right_after_renaming_uses_the_new_name() => Run((session, page) =>
    {
        ((NameBox)page.FindName("GroupName")).Text = "工作";
        Ask(page);

        Assert.Equal("工作", GroupConfigLoader.Load(_files.Groups).Groups[0].Name);
        Assert.Equal(["工作.lnk"], StartMenu());
        Answer(false, page);
        Assert.Equal([NotPinnedNotice("工作")], Texts);
        Assert.Empty(StartMenu());
    });

    [Theory]
    [InlineData(false, "沒有存下來：檔案正在被其他程式使用，或沒有寫入權限。")]
    [InlineData(true, "設定檔在別處改過，已重新載入，剛才的改動沒有存。")]
    public void Nothing_is_asked_when_the_change_cannot_be_saved(bool changedElsewhere, string notice) => Run((session, page) =>
    {
        session.RenameGroup("工作");
        using (changedElsewhere ? null : new HeldFile(_files.Groups))
        {
            if (changedElsewhere)
                File.WriteAllText(_files.Groups, Groups.Replace("開發", "別處改的"));
            Box(page).IsChecked = true;
        }
        Ui.Until(() => Box(page).IsEnabled, "可以再試");

        Assert.Equal([notice], Texts);
        Assert.False(Box(page).IsChecked);
        Assert.Empty(_taskbar.AppIds);
        Assert.Empty(StartMenu());
    });

    [Fact]
    public void Nothing_is_asked_when_the_shortcut_cannot_be_made() => Run((session, page) =>
    {
        Directory.CreateDirectory(_files.Icons);
        using (new FileStream(Path.Combine(_files.Icons, "dev.ico"), FileMode.Create, FileAccess.ReadWrite, FileShare.None))
        {
            Box(page).IsChecked = true;
            Ui.Until(() => _notices.Count > 0, "捷徑失敗的提示");
        }
        Ui.Until(() => Box(page).IsEnabled, "可以再試");

        Assert.Equal(["捷徑沒有更新：檔案正在被其他程式使用，或沒有寫入權限。"], Texts);
        Assert.False(Box(page).IsChecked);
        Assert.Empty(_taskbar.AppIds);
        Assert.Empty(StartMenu());
    });

    [Fact]
    public void Closing_does_not_wait_and_keeps_the_shortcut() => Run((session, page) =>
    {
        Ask(page);
        session.Close();
        _taskbar.Answers[0].SetResult(false);
        Ui.Settle();
        Rebuilt(session);

        Assert.Equal(["開發.lnk"], StartMenu());
        Assert.Empty(_notices);
    });

    [Fact]
    public void Window_closes_at_once_while_a_request_is_waiting() => Ui.Run(() =>
    {
        // 這裡直接用真的時鐘；視窗沒有顯示，所以一直等不到前景。
        var window = new SettingsWindow(_files, _ => Task.FromResult(_found), _taskbar);
        new System.Windows.Interop.WindowInteropHelper(window).EnsureHandle();
        var page = (GroupsPage)((ContentControl)window.FindName("PageHost")).Content;
        Ui.Until(() => Box(page).IsEnabled, "查釘選狀態");
        Box(page).IsChecked = true;
        Ui.Until(() => _taskbar.AppIds.Count == 1, "開始等前景");
        var closed = false;
        window.Closed += (_, _) => closed = true;
        var watch = Stopwatch.StartNew();

        window.CloseForExit();

        Assert.True(closed);
        Assert.InRange(watch.Elapsed.TotalSeconds, 0, 3);
        Assert.Equal(["開發.lnk"], StartMenu());
        Assert.Empty(_taskbar.Requested);
    });

    [Fact]
    public void Result_belongs_to_the_group_that_asked()
    {
        PutInStartMenu("chat", "通訊");
        Run((session, page) =>
        {
            Ask(page);
            session.Select("chat");
            Ui.Until(() => session.Pin == PinState.NotPinned, "查另一組");
            Assert.False(Box(page).IsEnabled);
            Assert.False(Box(page).IsChecked);
            Assert.False(ShowsWaiting(page));

            _taskbar.Answers[0].SetResult(false);
            Ui.Until(() => Box(page).IsEnabled, "另一組可以勾選");

            Assert.Equal([NotPinnedNotice("開發")], Texts);
            Assert.Equal(["通訊.lnk"], StartMenu());
            Assert.Equal("chat", session.SelectedId);
        });
    }

    [Fact]
    public void Success_shows_when_going_back_to_the_group() => Run((session, page) =>
    {
        Ask(page);
        session.Select("chat");
        _taskbar.Answers[0].SetResult(true);
        Ui.Until(() => Box(page).IsEnabled, "另一組可以勾選");
        Assert.False(Box(page).IsChecked);

        session.Select("dev");
        Ui.Until(() => session.Pin == PinState.Pinned, "回到原本那一組");

        Assert.True(Box(page).IsChecked);
        Assert.Empty(_notices);
    });

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Group_renamed_while_waiting_keeps_its_shortcut_up_to_date(bool pinned) => Run((session, page) =>
    {
        Ask(page);
        session.RenameGroup("工作");
        session.SaveNow();
        Rebuilt(session);
        Assert.Equal(["工作.lnk"], StartMenu());

        Answer(pinned, page);

        Assert.Equal(pinned ? ["工作.lnk"] : [], StartMenu());
        Assert.Equal(pinned ? [] : [NotPinnedNotice("工作")], Texts);
    });

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Group_deleted_while_waiting_loses_its_shortcut_quietly(bool pinned) => Run((session, page) =>
    {
        Ask(page);
        session.RemoveGroup();
        var undo = _notices[^1].Undo!;
        session.SaveNow();
        Rebuilt(session);
        Assert.Empty(StartMenu());

        Answer(pinned, page);
        Ui.Until(() => Box(page).IsEnabled, "請求結束");
        Assert.Equal(["已刪除「開發」。"], Texts);

        undo();
        session.SaveNow();
        Rebuilt(session);
        // 沒有釘選成功的就不該在開始功能表。
        Assert.Equal(pinned ? ["開發.lnk"] : [], StartMenu());
    });

    [Fact]
    public void Group_deleted_and_restored_while_waiting_gets_its_shortcut_back() => Run((session, page) =>
    {
        Ask(page);
        session.RemoveGroup();
        session.SaveNow();
        Rebuilt(session);
        Assert.Empty(StartMenu());

        _notices[^1].Undo!();
        session.SaveNow();
        Rebuilt(session);

        Assert.Equal(["開發.lnk"], StartMenu());
        Answer(true, page);
        Assert.True(Box(page).IsChecked);
    });

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void No_answer_for_a_minute_stops_waiting_but_a_late_one_still_counts(bool late) => Run((session, page) =>
    {
        Ask(page);
        _clock.Advance(TimeSpan.FromSeconds(59.9));
        Assert.True(ShowsWaiting(page));
        Assert.Empty(_notices);

        _clock.Advance(TimeSpan.FromSeconds(0.1));
        Ui.Until(() => Box(page).IsEnabled, "不再等");
        Assert.Equal([NoAnswer], Texts);
        Assert.False(ShowsWaiting(page));
        Assert.False(Box(page).IsChecked);
        Assert.Equal(["開發.lnk"], StartMenu());
        Assert.Equal(["TaskbarPop.Group.dev", "TaskbarPop.Settings"], _taskbar.AppIds);

        _taskbar.Answers[0].SetResult(late);
        Ui.Settle();
        Rebuilt(session);

        Assert.Equal(late, Box(page).IsChecked);
        Assert.Equal([NoAnswer], Texts);
        Assert.Equal(["開發.lnk"], StartMenu());
    });

    [Fact]
    public void Unticking_only_explains_how_to_unpin()
    {
        _found = PinState.Pinned;
        PutInStartMenu("dev", "開發");
        Run((_, page) =>
        {
            Assert.True(Box(page).IsChecked);

            Box(page).IsChecked = false;

            Assert.True(Box(page).IsChecked);
            Assert.Equal(["Windows 不讓程式取消釘選。請在工作列的圖示上按右鍵，選「從工作列取消釘選」。"], Texts);
            Assert.Empty(_taskbar.AppIds);
            Assert.Equal(["開發.lnk"], StartMenu());
        });
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Unticking_removes_the_icon_when_windows_lets_programs_do_it(bool succeeds)
    {
        _found = PinState.Pinned;
        _taskbar.IsDirect = true;
        var answer = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        _taskbar.UnpinAnswer = answer.Task;
        PutInStartMenu("dev", "開發");
        Run((session, page) =>
        {
            Box(page).IsChecked = false;

            // 等的時候不能再按，也不是在等使用者確認。
            Assert.Equal([ShortcutWriter.AppUserModelIdFor("dev")], _taskbar.Unpinned);
            Assert.True(Box(page).IsChecked);
            Assert.False(Box(page).IsEnabled);
            Assert.False(ShowsWaiting(page));

            if (succeeds)
            {
                _found = PinState.NotPinned;
                answer.SetResult(true);
            }
            else
            {
                answer.SetException(new COMException("測試", unchecked((int)0x80004005)));
            }
            Ui.Until(() => Box(page).IsEnabled, "取消釘選做完");
            Rebuilt(session);

            Assert.Equal(!succeeds, Box(page).IsChecked);
            Assert.Equal(succeeds ? [] : ["沒有取消釘選。請在工作列的圖示上按右鍵，選「從工作列取消釘選」。"], Texts);
            Assert.Empty(_taskbar.Requested);
            Assert.Equal(["開發.lnk"], StartMenu());
        });
    }

    [Fact]
    public void Unpinning_that_never_answers_stops_after_ten_seconds()
    {
        _found = PinState.Pinned;
        _taskbar.IsDirect = true;
        _taskbar.UnpinAnswer = new TaskCompletionSource<bool>().Task;
        Run((_, page) =>
        {
            Box(page).IsChecked = false;
            _clock.Advance(TimeSpan.FromSeconds(9.9));
            Ui.Settle();
            Assert.False(Box(page).IsEnabled);
            Assert.Empty(_notices);

            _clock.Advance(TimeSpan.FromSeconds(0.1));
            Ui.Until(() => Box(page).IsEnabled, "不再等");
            Assert.True(Box(page).IsChecked);
            Assert.Equal(["沒有取消釘選。請在工作列的圖示上按右鍵，選「從工作列取消釘選」。"], Texts);
        });
    }

    [Fact]
    public void Unpinning_one_group_does_not_change_another_selected_meanwhile()
    {
        _found = PinState.Pinned;
        _taskbar.IsDirect = true;
        var answer = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        _taskbar.UnpinAnswer = answer.Task;
        Run((session, page) =>
        {
            Box(page).IsChecked = false;
            session.Select("chat");
            Ui.Until(() => session.Pin == PinState.Pinned, "查另一組");
            Assert.False(Box(page).IsEnabled);

            // 只看取消完成的那一刻，不讓後面的重查蓋掉。
            var shown = new List<PinState>();
            session.PinChanged += () => shown.Add(session.Pin);
            _foundFor["dev"] = PinState.NotPinned;
            answer.SetResult(true);
            Ui.Until(() => Box(page).IsEnabled, "取消釘選做完");
            Rebuilt(session);

            Assert.True(Box(page).IsChecked);
            Assert.All(shown, pin => Assert.Equal(PinState.Pinned, pin));
        });
    }

    [Fact]
    public void Unpinning_right_after_pinning_is_believed_at_once()
    {
        _taskbar.IsDirect = true;
        Run((session, page) =>
        {
            Ask(page);
            _taskbar.Answers[^1].SetResult(true);
            Ui.Until(() => Box(page) is { IsEnabled: true, IsChecked: true }, "釘選做完");

            // 剛釘選的 5 秒內，平常查到沒有釘選是不採用的。
            Box(page).IsChecked = false;
            Ui.Until(() => Box(page).IsEnabled, "取消釘選做完");
            Rebuilt(session);

            Assert.False(Box(page).IsChecked);
            Assert.Empty(_notices);
        });
    }

    [Fact]
    public void Closing_while_unpinning_shows_nothing()
    {
        _found = PinState.Pinned;
        _taskbar.IsDirect = true;
        var answer = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        _taskbar.UnpinAnswer = answer.Task;
        Run((session, page) =>
        {
            Box(page).IsChecked = false;
            session.Close();
            var changes = 0;
            session.PinChanged += () => changes++;
            answer.SetResult(false);
            Ui.Settle();
            Assert.Equal(0, changes);
            Assert.Empty(_notices);
        });
    }

    [Fact]
    public void Pinning_directly_without_an_answer_offers_the_folder_too()
    {
        _taskbar.IsDirect = true;
        Run((_, page) =>
        {
            Ask(page);
            _clock.Advance(60 * Second);
            Ui.Until(() => Box(page).IsEnabled, "不再等");
            var notice = Assert.Single(_notices);
            Assert.Equal((true, "「開發」沒有釘選。請按「打開資料夾」，在它的捷徑上按右鍵，選「釘選到工作列」。"), (notice.OffersFolder, notice.Text));
            _taskbar.Answers[^1].SetResult(false);
            Ui.Settle();
        });
    }

    [Fact]
    public void Notice_button_opens_the_folder_and_the_next_notice_is_an_ordinary_one() => Ui.Run(() =>
    {
        _taskbar.IsDirect = true;
        using var screen = new SettingsScreen(_files, taskbar: _taskbar) { IsForeground = true };
        var page = screen.Groups();
        Ui.Until(() => Box(page).IsEnabled, "查釘選狀態");
        Ask(page);
        _taskbar.Answers[^1].SetResult(false);
        Ui.Until(() => screen.Notice is not null, "提示");
        Assert.StartsWith("「開發」沒有釘選。", screen.Notice);
        Assert.Equal("打開資料夾", screen.NoticeButton.Content);

        // 資料夾不在時打不開，測試就不會真的開視窗。
        Ui.Settle();
        // 剛做好的捷徑可能還在被讀取，例如防毒軟體，要等它放開。
        Ui.Until(() =>
        {
            try { Directory.Delete(_files.Shortcuts, recursive: true); }
            catch (IOException) { }
            return !Directory.Exists(_files.Shortcuts);
        }, "刪除捷徑資料夾");
        SettingsScreen.Click(screen.NoticeButton);

        Assert.StartsWith("打不開「捷徑資料夾」：", screen.Notice);
        Assert.Equal("知道了", screen.NoticeButton.Content);
        SettingsScreen.Click(screen.NoticeButton);
        Assert.Null(screen.Notice);
    });

    [Fact]
    public void Failing_to_pin_directly_offers_the_shortcuts_folder()
    {
        _taskbar.IsDirect = true;
        Run((session, page) =>
        {
            Ask(page);
            // 不會有確認，所以不說在等。
            Assert.False(ShowsWaiting(page));
            _taskbar.Answers[^1].SetResult(false);
            Ui.Until(() => Box(page).IsEnabled, "請求結束");
            Rebuilt(session);

            Assert.False(Box(page).IsChecked);
            var notice = Assert.Single(_notices);
            Assert.Equal("「開發」沒有釘選。請按「打開資料夾」，在它的捷徑上按右鍵，選「釘選到工作列」。", notice.Text);
            Assert.True(notice.OffersFolder);
            Assert.Empty(StartMenu());
        });
    }

    [Fact]
    public void Box_is_disabled_for_an_empty_group_and_when_the_state_is_unknown() => Run((session, page) =>
    {
        Assert.True(Box(page).IsEnabled);
        Assert.Null(Box(page).ToolTip);

        session.Select("empty");
        Ui.Until(() => session.Pin == PinState.NotPinned, "查空的群組");
        Assert.False(Box(page).IsEnabled);
        Assert.Equal("先加入至少一個 App。", Box(page).ToolTip);

        _found = PinState.Unknown;
        session.Select("chat");
        Rebuilt(session);
        Assert.Equal(PinState.Unknown, session.Pin);
        Assert.False(Box(page).IsEnabled);
        Assert.Null(Box(page).ToolTip);
    });

    [Theory]
    [InlineData(true, true)]
    [InlineData(true, false)]
    [InlineData(false, true)]
    public void Old_hint_is_shown_only_when_windows_cannot_be_asked(bool supported, bool hasStartMenu)
    {
        _taskbar.IsSupported = supported;
        Run((session, page) =>
        {
            session.RenameGroup("工作");
            session.SaveNow();
            Ui.Until(() => session.CanPin, "捷徑做好");

            Assert.Equal(supported, ((UIElement)page.FindName("PinRow")).Visibility == Visibility.Visible);
            Assert.Equal(!supported, ((UIElement)page.FindName("PinInfo")).Visibility == Visibility.Visible);
            Assert.Equal(supported && hasStartMenu, Box(page).IsEnabled);
            Assert.Empty(StartMenu());
        }, hasStartMenu ? _files : _files with { StartMenu = null });
    }

    [Fact]
    public void Restored_group_gets_its_start_menu_shortcut_back()
    {
        PutInStartMenu("dev", "開發");
        Run((session, _) =>
        {
            session.RemoveGroup();
            session.SaveNow();
            Rebuilt(session);
            Assert.False(Directory.Exists(_files.StartMenu));

            _notices[^1].Undo!();
            session.SaveNow();
            Rebuilt(session);

            Assert.Equal(["開發.lnk"], StartMenu());
            Assert.Equal(2, Directory.GetFiles(_files.Shortcuts).Length);
        });
    }
}
