using System.ComponentModel;
using System.Windows;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using Microsoft.Win32;
using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.Settings;
using TaskbarPop.UI;
using TaskbarPop.Update;

namespace TaskbarPop.Tests;

// 會改 TASKBARPOP_HOME，不能和其他用到它的測試同時跑。
[Collection(AppPaths.HomeVariable)]
public sealed class GeneralPageTests : IDisposable
{
    private const string Command = "\"C:\\x\\TaskbarPop.exe\" --background";

    private readonly TempFolder _temp = new();
    // 更新的按鈕與連結都不會真的送出或打開。
    private readonly List<PopRequest> _sent = [];
    private readonly List<(string Name, string Page)> _opened = [];
    private Task<bool> _answer = Task.FromResult(true);
    private string? _openProblem;
    // null 時照這台電腦實際的情況。
    private Func<UpdateState, UpdateState>? _checkWriter;
    private SettingsFiles _files;
    private readonly string _root = $@"Software\TaskbarPop-test-{Guid.NewGuid():N}";
    private readonly string? _before = Environment.GetEnvironmentVariable(AppPaths.HomeVariable);

    public GeneralPageTests()
    {
        Environment.SetEnvironmentVariable(AppPaths.HomeVariable, null);
        _files = new SettingsFiles(
            _temp.File("groups.json"), _temp.File("settings.json"), _temp.File("shortcuts"), _temp.File("icons"), _temp.File("TaskbarPop.exe"),
            UpdateState: _temp.File(@"updates\state.json"));
    }

    public void Dispose()
    {
        Environment.SetEnvironmentVariable(AppPaths.HomeVariable, _before);
        Registry.CurrentUser.DeleteSubKeyTree(_root, throwOnMissingSubKey: false);
        _temp.Dispose();
    }

    private void Run(Action<GeneralPage, ToggleButton> test) => Ui.Run(() =>
    {
        var session = new GroupsSession(_files, _ => Task.FromResult(PinState.Unknown));
        session.Open();
        var look = new LookSettings(_files.Settings);
        look.Reload();
        var page = new GeneralPage(
            session, _files, new AutoStart($@"{_root}\Run", $@"{_root}\Approved", @"C:\x\TaskbarPop.exe"), look, new LiveTexts(),
            new UpdateActions(
                request =>
                {
                    _sent.Add(request);
                    return _answer;
                },
                (name, address) =>
                {
                    _opened.Add((name, address.AbsoluteUri));
                    return _openProblem;
                }), _checkWriter);
        try { test(page, (ToggleButton)page.FindName("AutoStartSwitch")); }
        finally
        {
            page.Dispose();
            look.Dispose();
            session.Close();
        }
    });

    private object? Read(string key)
    {
        using var opened = Registry.CurrentUser.OpenSubKey($@"{_root}\{key}");
        return opened?.GetValue("TaskbarPop");
    }

    private void Write(string key, object value)
    {
        using var opened = Registry.CurrentUser.CreateSubKey($@"{_root}\{key}");
        opened.SetValue("TaskbarPop", value);
    }

    [Fact]
    public void Switch_turns_the_startup_entry_on_and_off() => Run((_, autoStart) =>
    {
        Assert.True(autoStart.IsEnabled);
        Assert.False(autoStart.IsChecked);

        autoStart.IsChecked = true;
        Assert.Equal(Command, Read("Run"));

        autoStart.IsChecked = false;
        Assert.Null(Read("Run"));
    });

    [Fact]
    public void An_entry_disabled_in_windows_shows_as_off_and_can_be_turned_on_again() => Run((page, autoStart) =>
    {
        autoStart.IsChecked = true;
        Write("Approved", new byte[] { 3, 0, 0, 0 });
        page.Refresh();
        Assert.False(autoStart.IsChecked);
        Assert.Equal(Command, Read("Run"));

        autoStart.IsChecked = true;

        Assert.Null(Read("Approved"));
        Assert.Equal(Command, Read("Run"));
        page.Refresh();
        Assert.True(autoStart.IsChecked);
    });

    [Fact]
    public void Switch_is_disabled_with_a_custom_home() => Run((page, autoStart) =>
    {
        Environment.SetEnvironmentVariable(AppPaths.HomeVariable, _temp.Path);
        page.Refresh();

        Assert.False(autoStart.IsEnabled);
        Assert.Null(Read("Run"));
    });

    private static ToggleButton OpenWindows(GeneralPage page) => (ToggleButton)page.FindName("OpenWindowsSwitch");

    [Fact]
    public void Switching_to_open_windows_is_on_by_default_and_saved_both_ways() => Run((page, _) =>
    {
        var openWindows = OpenWindows(page);
        Assert.True(openWindows.IsChecked);
        Assert.False(File.Exists(_files.Settings));

        openWindows.IsChecked = false;
        Assert.Equal("{ \"whenRunning\": \"launch\" }\n", File.ReadAllText(_files.Settings));
        Assert.False(openWindows.IsChecked);

        openWindows.IsChecked = true;
        Assert.Equal("{ \"whenRunning\": \"switch\" }\n", File.ReadAllText(_files.Settings));
        Assert.True(openWindows.IsChecked);
    });

    [Fact]
    public void Switching_to_open_windows_follows_the_file() => Run((page, _) =>
    {
        var openWindows = OpenWindows(page);
        const string Launch = "{ \"style\": \"fan\", \"whenRunning\": \"launch\" }";

        File.WriteAllText(_files.Settings, Launch);
        Ui.Until(() => openWindows.IsChecked == false, "開關跟著檔案關掉");
        // 只是更新畫面，不能又存一次。
        Assert.Equal(Launch, File.ReadAllText(_files.Settings));

        File.WriteAllText(_files.Settings, "{ \"style\": \"fan\" }");
        Ui.Until(() => openWindows.IsChecked == true, "開關跟著檔案打開");
        Assert.Equal("{ \"style\": \"fan\" }", File.ReadAllText(_files.Settings));
    });

    [Theory]
    [InlineData("switch", true)]
    [InlineData("launch", false)]
    public void Switching_to_open_windows_goes_back_when_it_cannot_be_saved(string stored, bool on)
    {
        // 存不進去會寫 error.log，不能寫到使用者的那一份。
        using var home = new TestHome(_temp);
        var content = $"{{ \"whenRunning\": \"{stored}\" }}";
        File.WriteAllText(_files.Settings, content);
        Run((page, _) =>
        {
            var openWindows = OpenWindows(page);
            var notices = new List<string>();
            page.Noticed += n => notices.Add(n.Text);
            Assert.Equal(on, openWindows.IsChecked);

            File.SetAttributes(_files.Settings, FileAttributes.ReadOnly);
            try { openWindows.IsChecked = !on; }
            finally { File.SetAttributes(_files.Settings, FileAttributes.Normal); }

            Assert.Equal(on, openWindows.IsChecked);
            Assert.Equal(["沒有存下來：檔案正在被其他程式使用，或沒有寫入權限。"], notices);
            Assert.Equal(content, File.ReadAllText(_files.Settings));
            Assert.Contains("System.UnauthorizedAccessException", TestHome.ErrorLog);
        });
    }

    [Fact]
    public void Opening_the_file_needs_a_file() => Run((page, _) =>
    {
        var open = (Button)page.FindName("OpenGroups");
        Assert.False(open.IsEnabled);

        File.WriteAllText(_files.Groups, "{ \"groups\": [] }");

        Ui.Until(() => open.IsEnabled, "檔案出現後可以按");
    });

    /* ---------- 更新 ---------- */

    private const string NotesPage = "https://github.com/evanz1215/TaskbarPop/releases/tag/v1.1.0";
    private const string LatestPage = "https://github.com/evanz1215/TaskbarPop/releases/latest";

    private static readonly DateTimeOffset CheckedAt = new(new DateTime(2026, 12, 27, 15, 4, 5, DateTimeKind.Local));

    private void WriteUpdate(UpdateStatus status) => new UpdateState
    {
        Status = status, Percent = 42, LastChecked = CheckedAt, Manifest = new UpdateManifest("1.1.0", 2_000_000, new string('a', 64), "AAAA"),
    }.Write(_files.UpdateState!);

    private static T Find<T>(GeneralPage page, string name) where T : class => (T)page.FindName(name);

    /// <param name="request">按下按鈕送出的要求；null 時按鈕停用。</param>
    [Theory]
    [InlineData("None", true, "還沒檢查過更新。", "檢查更新", "CheckUpdate", null, null)]
    [InlineData("UpToDate", true, "已經是最新版。上次檢查：2026/12/27 下午3:04", "檢查更新", "CheckUpdate", null, null)]
    [InlineData("Checking", true, "正在檢查更新…", "檢查更新", null, null, null)]
    [InlineData("Available", true, "有新版 1.1.0。", "立即更新", "UpdateNow", "更新內容", NotesPage)]
    [InlineData("Downloading", true, "正在下載 1.1.0（42%）", "取消", "CancelUpdate", "更新內容", NotesPage)]
    [InlineData("Ready", true, "1.1.0 已下載，會在你沒用電腦時安裝。", "立即更新", "UpdateNow", "更新內容", NotesPage)]
    [InlineData("Ready", false, "有新版 1.1.0。", "立即更新", "UpdateNow", "更新內容", NotesPage)]
    [InlineData("Installing", true, "正在安裝 1.1.0…", "立即更新", null, null, null)]
    [InlineData("CheckFailed", true, "無法檢查更新，請確認網路連線。", "再試一次", "CheckUpdate", null, null)]
    [InlineData("DownloadFailed", true, "沒有下載成功。", "再試一次", "UpdateNow", "手動下載", LatestPage)]
    [InlineData("InstallFailed", true, "1.1.0 沒有裝好。", "再試一次", "UpdateNow", "手動下載", LatestPage)]
    public void Every_update_status_has_its_text_button_and_link(
        string status, bool isAutomatic, string text, string button, string? request, string? link, string? address)
    {
        File.WriteAllText(_files.Settings, $$"""{ "autoUpdate": "{{(isAutomatic ? "on" : "off")}}" }""");
        WriteUpdate(Enum.Parse<UpdateStatus>(status));
        Run((page, _) =>
        {
            Assert.Equal($"版本 {UpdateVersion.Current}", Find<TextBlock>(page, "VersionText").Text);
            Assert.Equal(text, Find<TextBlock>(page, "StatusText").Text);
            var action = Find<Button>(page, "UpdateButton");
            Assert.Equal((button, request is not null), (action.Content, action.IsEnabled));
            Assert.Equal(button, UIElementAutomationPeer.CreatePeerForElement(action).GetName());
            if (request is not null)
            {
                SettingsScreen.Click(action);
                Assert.Equal([request], _sent.Select(r => r.Kind.ToString()));
            }

            var more = Find<Button>(page, "UpdateLink");
            Assert.Equal(link is not null, more.Visibility == Visibility.Visible);
            if (link is null)
                return;
            Assert.Equal(link, UIElementAutomationPeer.CreatePeerForElement(more).GetName());
            SettingsScreen.Click(more);
            Assert.Equal([(link, address!)], _opened);
        });
    }

    /// <summary>停在安裝中的狀態檔，寫的程序已經不在；回傳檔案的內容。</summary>
    private string WriteUnfinishedInstall()
    {
        new UpdateState
        {
            Status = UpdateStatus.Installing, LastChecked = CheckedAt, InstallAttempts = 1,
            Manifest = new UpdateManifest("9.9.9", 2_000_000, new string('a', 64), "AAAA"),
        }.Write(_files.UpdateState!);
        var own = $"\"processId\":{Environment.ProcessId}";
        var content = File.ReadAllText(_files.UpdateState!);
        Assert.Contains(own, content);
        content = content.Replace(own, "\"processId\":-1");
        File.WriteAllText(_files.UpdateState!, content);
        return content;
    }

    private static (string Text, object Button, bool Works, object? Link, Visibility) Shown(GeneralPage page)
    {
        var (button, link) = (Find<Button>(page, "UpdateButton"), Find<Button>(page, "UpdateLink"));
        return (Find<TextBlock>(page, "StatusText").Text, button.Content, button.IsEnabled, link.Content, link.Visibility);
    }

    [Fact]
    public void Install_that_nobody_is_doing_any_more_is_shown_as_failed_without_writing()
    {
        var content = WriteUnfinishedInstall();
        Run((page, _) =>
        {
            Assert.Equal(("9.9.9 沒有裝好。", "再試一次", true, "手動下載", Visibility.Visible), Shown(page));
            SettingsScreen.Click(Find<Button>(page, "UpdateButton"));
            Assert.Equal([PopRequest.UpdateNow], _sent);
        });
        Assert.Equal(content, File.ReadAllText(_files.UpdateState!));
    }

    [Fact]
    public void Install_is_looked_at_again_until_setup_is_gone()
    {
        var content = WriteUnfinishedInstall();
        var (setupRuns, looks) = (true, 0);
        _checkWriter = state =>
        {
            looks++;
            return state.IfWriterIsGone(_ => false, () => setupRuns, () => false, "1.0.0");
        };
        Run((page, _) =>
        {
            Ui.Until(() => looks >= 3, "一直再看");
            Assert.Equal(("正在安裝 9.9.9…", "立即更新", false, null, Visibility.Collapsed), Shown(page));

            // 狀態檔沒有變，要自己發現安裝檔結束了。
            setupRuns = false;
            Ui.Until(() => Find<Button>(page, "UpdateButton").IsEnabled, "安裝檔結束後可以再試一次");
            Assert.Equal(("9.9.9 沒有裝好。", "再試一次", true, "手動下載", Visibility.Visible), Shown(page));
        });
        Assert.Equal(content, File.ReadAllText(_files.UpdateState!));
    }

    [Fact]
    public void Automatic_updates_are_on_by_default_and_switching_changes_nothing_else() => Run((page, _) =>
    {
        var automatic = Find<ToggleButton>(page, "AutoUpdateSwitch");
        Assert.True(automatic.IsChecked);
        Assert.Equal("自動更新", UIElementAutomationPeer.CreatePeerForElement(automatic).GetName());
        Assert.False(File.Exists(_files.Settings));

        const string Others = "\"style\": \"fan\", \"whenRunning\": \"launch\", \"mine\": [ 1, 2 ]";
        File.WriteAllText(_files.Settings, $"{{ {Others} }}");
        automatic.IsChecked = false;
        Assert.Equal($"{{ {Others}, \"autoUpdate\": \"off\" }}\n", File.ReadAllText(_files.Settings));
        Assert.False(automatic.IsChecked);

        automatic.IsChecked = true;
        Assert.Equal($"{{ {Others}, \"autoUpdate\": \"on\" }}\n", File.ReadAllText(_files.Settings));
        Assert.True(automatic.IsChecked);

        File.WriteAllText(_files.Settings, "{ \"autoUpdate\": \"off\" }");
        Ui.Until(() => automatic.IsChecked == false, "開關跟著檔案關掉");
        Assert.Equal("{ \"autoUpdate\": \"off\" }", File.ReadAllText(_files.Settings));
    });

    [Fact]
    public void Without_updates_both_rows_are_hidden_and_nothing_is_created()
    {
        _files = _files with { UpdateState = null };
        Run((page, _) =>
        {
            Assert.Equal(
                (Visibility.Collapsed, Visibility.Collapsed),
                (Find<Border>(page, "AutoUpdateRow").Visibility, Find<Border>(page, "VersionRow").Visibility));
            Assert.False(Directory.Exists(_temp.File("updates")));
        });
        // 測試不是從安裝的位置執行。
        Assert.Null(SettingsFiles.ForCurrentUser().UpdateState);
    }

    [Fact]
    public void Button_waits_for_the_background_program_and_says_when_there_is_no_answer() => Run((page, _) =>
    {
        var notices = new List<string>();
        page.Noticed += n => notices.Add(n.Text);
        var button = Find<Button>(page, "UpdateButton");
        var answer = new TaskCompletionSource<bool>();
        _answer = answer.Task;

        SettingsScreen.Click(button);
        Assert.False(button.IsEnabled);
        // 等的時候畫面更新，按鈕也不能又可以按。
        page.Refresh();
        Assert.False(button.IsEnabled);
        SettingsScreen.Click(button);
        Assert.Equal([PopRequest.CheckUpdate], _sent);

        answer.SetResult(false);
        Ui.Until(() => button.IsEnabled, "可以再按");
        Assert.Equal([Texts.Current.BackgroundNotResponding], notices);
    });

    [Fact]
    public void Page_that_cannot_be_opened_is_reported()
    {
        _openProblem = "打不開";
        WriteUpdate(UpdateStatus.Available);
        Run((page, _) =>
        {
            var notices = new List<string>();
            page.Noticed += n => notices.Add(n.Text);

            SettingsScreen.Click(Find<Button>(page, "UpdateLink"));

            Assert.Equal(["打不開"], notices);
        });
    }

    /// <param name="failures">前幾次送不到；-1 是一直送不到。</param>
    [Theory]
    [InlineData(0, true, 0)]
    [InlineData(3, true, 1)]
    [InlineData(-1, false, 1)]
    public void Background_program_is_started_only_when_it_does_not_answer(int failures, bool expected, int starts)
    {
        var (sent, started, startedAfter) = (0, 0, 0);

        var arrived = UpdateActions.SendOrStart(
            PopRequest.UpdateNow,
            request =>
            {
                Assert.Same(PopRequest.UpdateNow, request);
                Thread.Sleep(5);
                return ++sent > failures && failures >= 0;
            },
            () => (started, startedAfter) = (started + 1, sent), TimeSpan.FromMilliseconds(failures < 0 ? 100 : 10_000));

        Assert.Equal((expected, starts, starts), (arrived, started, startedAfter));
        if (expected)
            Assert.Equal(failures + 1, sent);
    }

    [Fact]
    public void Background_program_that_cannot_be_started_is_not_waited_for()
    {
        using var home = new TestHome(_temp);
        var sent = 0;

        Assert.False(UpdateActions.SendOrStart(
            PopRequest.CheckUpdate, _ => ++sent < 0, () => throw new Win32Exception(5), TimeSpan.FromSeconds(10)));

        Assert.Equal(1, sent);
        Assert.Contains("System.ComponentModel.Win32Exception", TestHome.ErrorLog);
    }
}
