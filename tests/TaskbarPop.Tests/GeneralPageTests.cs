using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using Microsoft.Win32;
using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.Settings;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

// 會改 TASKBARPOP_HOME，不能和其他用到它的測試同時跑。
[Collection(AppPaths.HomeVariable)]
public sealed class GeneralPageTests : IDisposable
{
    private const string Command = "\"C:\\x\\TaskbarPop.exe\" --background";

    private readonly TempFolder _temp = new();
    private readonly SettingsFiles _files;
    private readonly string _root = $@"Software\TaskbarPop-test-{Guid.NewGuid():N}";
    private readonly string? _before = Environment.GetEnvironmentVariable(AppPaths.HomeVariable);

    public GeneralPageTests()
    {
        Environment.SetEnvironmentVariable(AppPaths.HomeVariable, null);
        _files = new SettingsFiles(
            _temp.File("groups.json"), _temp.File("settings.json"), _temp.File("shortcuts"), _temp.File("icons"), _temp.File("TaskbarPop.exe"));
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
            session, _files, new AutoStart($@"{_root}\Run", $@"{_root}\Approved", @"C:\x\TaskbarPop.exe"), look, new LiveTexts());
        try { test(page, (ToggleButton)page.FindName("AutoStartSwitch")); }
        finally
        {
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
}
