using System.Diagnostics;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using Microsoft.Win32;
using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.Settings;
using TaskbarPop.UI;
using TaskbarPop.Update;

namespace TaskbarPop.Tests;

/// <summary>視窗開在旁邊時，別處的改動會自己出現。登錄都用暫時的機碼，視窗在螢幕外而且沒有啟用過。</summary>
// 會寫 error.log。
[Collection(AppPaths.HomeVariable)]
public sealed class LiveUpdateTests : IDisposable
{
    private const string Groups = """{ "groups": [ { "id": "dev", "name": "開發", "items": [ { "name": "A", "path": "D:\\x\\a.exe" } ] } ] }""";

    private readonly TempFolder _temp = new();
    private readonly TestHome _home;
    private readonly SettingsFiles _files;
    private readonly string _root = $@"Software\TaskbarPop-test-{Guid.NewGuid():N}";
    private PinState _found = PinState.NotPinned;
    private int _searches;
    private bool _activated;

    public LiveUpdateTests()
    {
        _home = new TestHome(_temp);
        _files = new SettingsFiles(
            _temp.File("groups.json"), _temp.File("settings.json"), _temp.File("shortcuts"), _temp.File("icons"), _temp.File("TaskbarPop.exe"),
            _temp.File("start"), _temp.File(@"updates\state.json"));
        File.WriteAllText(_files.Exe, "");
        File.WriteAllText(_files.Groups, Groups);
    }

    public void Dispose()
    {
        Registry.CurrentUser.DeleteSubKeyTree(_root, throwOnMissingSubKey: false);
        _home.Dispose();
        _temp.Dispose();
    }

    /// <param name="page">導覽的第幾頁。</param>
    private void Run(int page, Action<SettingsWindow, object> test) => Ui.Run(() =>
    {
        var window = new SettingsWindow(
            _files,
            _ =>
            {
                _searches++;
                return Task.FromResult(_found);
            },
            new FakePin(),
            new AutoStart($@"{_root}\Run", $@"{_root}\StartupApproved\Run", @"C:\x\TaskbarPop.exe"),
            $@"{_root}\Taskband", $@"{_root}\Personalize")
        {
            ShowActivated = false,
            ShowInTaskbar = false,
            WindowStartupLocation = WindowStartupLocation.Manual,
            Left = -20000,
            Top = -20000,
        };
        // 別的視窗關閉時，Windows 也不會挑中它。
        window.SourceInitialized += (_, _) => NativeMethods.PreventActivation(new WindowInteropHelper(window).Handle);
        window.Activated += (_, _) => _activated = true;
        window.Show();
        try
        {
            ((ListBox)window.FindName("Nav")).SelectedIndex = page;
            test(window, ((ContentControl)window.FindName("PageHost")).Content);
        }
        finally
        {
            window.Close();
        }
        Assert.Equal("", TestHome.ErrorLog);
    });

    private void Write(string key, string name, object value)
    {
        using var opened = Registry.CurrentUser.CreateSubKey($@"{_root}\{key}");
        opened.SetValue(name, value);
    }

    /* ---------- 開機自動啟動 ---------- */

    private void WriteRun() => Write("Run", "TaskbarPop", "x");

    private void WriteApproved(byte mark) => Write(@"StartupApproved\Run", "TaskbarPop", new byte[] { mark, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 });

    private void RunGeneral(Action<SettingsWindow, ToggleButton> test) =>
        Run(2, (window, page) => test(window, (ToggleButton)((GeneralPage)page).FindName("AutoStartSwitch")));

    private void Becomes(ToggleButton autoStart, bool on, string after)
    {
        Ui.Until(() => autoStart.IsChecked == on, after, seconds: 2);
        Assert.False(_activated);
    }

    [Fact]
    public void Startup_entry_changed_elsewhere_is_shown_every_time()
    {
        WriteRun();
        WriteApproved(2);
        RunGeneral((_, autoStart) =>
        {
            Assert.True(autoStart.IsChecked);

            WriteApproved(3);
            Becomes(autoStart, false, "停用");
            WriteApproved(2);
            Becomes(autoStart, true, "啟用");
            WriteApproved(3);
            Becomes(autoStart, false, "再停用");
            WriteApproved(2);
            Becomes(autoStart, true, "再啟用");

            using (var run = Registry.CurrentUser.OpenSubKey($@"{_root}\Run", writable: true)!)
                run.DeleteValue("TaskbarPop");
            Becomes(autoStart, false, "刪掉啟動項目");
        });
    }

    [Fact]
    public void Startup_entry_disabled_for_the_first_time_is_shown()
    {
        WriteRun();
        RunGeneral((_, autoStart) =>
        {
            Assert.True(autoStart.IsChecked);

            WriteApproved(3);

            Becomes(autoStart, false, "建立機碼並停用");
        });
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Startup_key_deleted_and_made_again_is_still_followed(bool atOnce)
    {
        WriteRun();
        WriteApproved(3);
        RunGeneral((_, autoStart) =>
        {
            Assert.False(autoStart.IsChecked);

            Registry.CurrentUser.DeleteSubKeyTree($@"{_root}\StartupApproved");
            if (!atOnce)
                Becomes(autoStart, true, "刪掉停用標記的機碼");
            WriteApproved(2);
            Becomes(autoStart, true, "重建後是啟用");
            WriteApproved(3);
            Becomes(autoStart, false, "重建後停用");
        });
    }

    [Fact]
    public void Nothing_is_updated_after_closing()
    {
        WriteRun();
        WriteApproved(2);
        RunGeneral((window, autoStart) =>
        {
            WriteApproved(3);
            Becomes(autoStart, false, "關閉前會更新");
            // 已經收到變動、還沒通知時就關閉。
            WriteApproved(2);
            Ui.Wait(50);
            window.Close();
            Ui.Wait(500);
            Assert.False(autoStart.IsChecked);

            WriteApproved(3);
            WriteApproved(2);
            Ui.Wait(500);
            Assert.False(autoStart.IsChecked);
        });
    }

    /* ---------- 更新 ---------- */

    private void WriteUpdate(UpdateStatus status, int percent = 0) => new UpdateState
    {
        Status = status, Percent = percent, Manifest = new UpdateManifest("1.1.0", 2_000_000, new string('a', 64), "AAAA"),
        LastChecked = DateTimeOffset.UtcNow,
    }.Write(_files.UpdateState!);

    private void RunUpdate(Action<SettingsWindow, TextBlock, Button> test) => Run(2, (window, page) => test(
        window, (TextBlock)((GeneralPage)page).FindName("StatusText"), (Button)((GeneralPage)page).FindName("UpdateButton")));

    [Fact]
    public void Update_status_written_by_the_background_program_is_shown() => RunUpdate((_, status, button) =>
    {
        Assert.Equal(("還沒檢查過更新。", "檢查更新"), (status.Text, button.Content));

        WriteUpdate(UpdateStatus.Checking);
        Ui.Until(() => status.Text == "正在檢查更新…", "檢查中");
        Assert.False(button.IsEnabled);

        WriteUpdate(UpdateStatus.Ready);
        Ui.Until(() => status.Text == "1.1.0 已下載，會在你沒用電腦時安裝。", "已下載");
        Assert.Equal((true, "立即更新"), (button.IsEnabled, button.Content));

        File.WriteAllText(_files.Settings, """{ "autoUpdate": "off" }""");
        Ui.Until(() => status.Text == "有新版 1.1.0。", "在別處關掉自動更新");

        File.Delete(_files.UpdateState!);
        Ui.Until(() => status.Text == "還沒檢查過更新。", "狀態檔不見了");
        Assert.False(_activated);
    });

    [Fact]
    public void Download_progress_written_ten_times_in_a_row_keeps_updating() => RunUpdate((_, status, _) =>
    {
        var before = new HashSet<string>();
        for (var i = 1; i <= 10; i++)
        {
            WriteUpdate(UpdateStatus.Downloading, i * 10);
            // 和背景程式寫進度的間隔相同。
            Ui.Wait(500);
            if (i < 10)
                before.Add(status.Text);
        }
        // 不能等到全部寫完才更新。
        Assert.True(before.Count >= 5, string.Join("、", before));
        Ui.Until(() => status.Text == "正在下載 1.1.0（100%）", "最後一次");
    });

    [Fact]
    public void Last_status_is_shown_after_ten_writes_at_once() => RunUpdate((_, status, _) =>
    {
        for (var i = 1; i <= 10; i++)
            WriteUpdate(UpdateStatus.Downloading, i * 9);

        Ui.Until(() => status.Text == "正在下載 1.1.0（90%）", "最後一次");
    });

    [Fact]
    public void Update_status_that_cannot_be_read_for_a_while_is_kept() => RunUpdate((_, status, _) =>
    {
        WriteUpdate(UpdateStatus.Ready);
        Ui.Until(() => status.Text == "1.1.0 已下載，會在你沒用電腦時安裝。", "已下載");

        WriteUpdate(UpdateStatus.InstallFailed);
        using (new HeldFile(_files.UpdateState!, FileShare.None))
        {
            Ui.Wait(600);
            Assert.Equal("1.1.0 已下載，會在你沒用電腦時安裝。", status.Text);
        }

        Ui.Until(() => status.Text == "1.1.0 沒有裝好。", "放開之後");
    });

    [Fact]
    public void Update_status_is_not_followed_after_closing() => RunUpdate((window, status, _) =>
    {
        WriteUpdate(UpdateStatus.Ready);
        // 已經收到變動、還沒通知時就關閉。
        Ui.Wait(50);
        window.Close();
        Ui.Wait(600);

        Assert.Equal("還沒檢查過更新。", status.Text);
    });

    /* ---------- 釘選 ---------- */

    private void ChangeTaskband() => Write("Taskband", "Favorites", Guid.NewGuid().ToByteArray());

    private void RunPin(Action<SettingsWindow, GroupsPage, CheckBox> test)
    {
        ChangeTaskband();
        Run(0, (window, page) =>
        {
            var box = (CheckBox)((GroupsPage)page).FindName("PinBox");
            Ui.Until(() => box.IsEnabled, "查釘選狀態");
            test(window, (GroupsPage)page, box);
        });
    }

    [Fact]
    public void Pinning_and_unpinning_on_the_taskbar_is_shown()
    {
        _found = PinState.Pinned;
        RunPin((_, _, box) =>
        {
            Assert.True(box.IsChecked);

            _found = PinState.NotPinned;
            ChangeTaskband();
            Ui.Until(() => box.IsChecked == false, "取消釘選", seconds: 3);

            _found = PinState.Pinned;
            ChangeTaskband();
            Ui.Until(() => box.IsChecked == true, "釘選", seconds: 3);
            Assert.False(_activated);
        });
    }

    [Fact]
    public void Taskbar_that_changes_later_than_the_registry_is_searched_again()
    {
        _found = PinState.Pinned;
        RunPin((_, _, box) =>
        {
            var before = _searches;
            var since = Stopwatch.StartNew();
            ChangeTaskband();
            Ui.Until(() => _searches > before, "馬上查一次", seconds: 1);
            Ui.Wait(1000);
            Assert.True(box.IsChecked);
            _found = PinState.NotPinned;

            Ui.Until(() => box.IsChecked == false, "補查", seconds: 3 - since.Elapsed.TotalSeconds);
        });
    }

    [Fact]
    public void Taskbar_is_not_searched_again_after_closing() => RunPin((window, _, _) =>
    {
        var before = _searches;
        ChangeTaskband();
        Ui.Until(() => _searches > before, "馬上查一次", seconds: 1);

        window.Close();
        var closed = _searches;
        ChangeTaskband();
        Ui.Wait(1500);

        Assert.Equal(closed, _searches);
    });

    [Fact]
    public void Taskbar_is_not_searched_when_nothing_changes() => RunPin((_, _, _) =>
    {
        Ui.Wait(300);
        var before = _searches;

        Ui.Wait(3000);

        Assert.Equal(before, _searches);
    });

    [Fact]
    public void Name_being_typed_is_left_alone() => RunPin((window, page, box) =>
    {
        var name = (NameBox)page.FindName("GroupName");
        // 不設定焦點：那會啟用視窗，搶走使用者的焦點。名稱欄只在失去焦點或重填時會動到輸入的內容，兩者都看得出來。
        var focused = FocusManager.GetFocusedElement(window);
        var lost = 0;
        name.LostKeyboardFocus += (_, _) => lost++;
        name.LostFocus += (_, _) => lost++;
        // 結尾的空白不會存，重填名稱時就會不見。
        name.Text = "開發組 ";
        name.CaretIndex = 2;
        Ui.Wait(1000);
        Assert.False(box.IsChecked);

        _found = PinState.Pinned;
        ChangeTaskband();
        WriteRun();
        Ui.Until(() => box.IsChecked == true, "收到變動", seconds: 3);
        // 等到補查都做完。
        Ui.Wait(2500);

        Assert.Equal("開發組 ", name.Text);
        Assert.Equal(2, name.CaretIndex);
        Assert.Equal(0, lost);
        Assert.Same(focused, FocusManager.GetFocusedElement(window));
        Assert.False(_activated);
    });

    /* ---------- 深淺色 ---------- */

    [Fact]
    public void Preview_follows_the_system_theme_without_playing()
    {
        File.WriteAllText(_files.Settings, "{ \"theme\": \"system\" }");
        Write("Personalize", "SystemUsesLightTheme", 0);
        Run(1, (_, content) =>
        {
            var stage = ((LookPage)content).Stage;
            Color Taskbar() => ((SolidColorBrush)stage.Children.OfType<Border>().Single().Background).Color;
            Ui.Until(() => stage is { View: not null, IsPlaying: false }, "預覽播完");
            Assert.Equal(Color.FromRgb(0x20, 0x20, 0x20), Taskbar());
            var played = false;
            void Watch(object? sender, EventArgs e) => played |= stage.IsPlaying;
            CompositionTarget.Rendering += Watch;
            try
            {
                Write("Personalize", "SystemUsesLightTheme", 1);
                Ui.Until(() => Taskbar() == Color.FromRgb(0xEE, 0xEE, 0xEE), "換成淺色", seconds: 2);
                Ui.Wait(300);
            }
            finally
            {
                CompositionTarget.Rendering -= Watch;
            }

            Assert.False(played);
            Assert.False(_activated);
        });
    }
}
