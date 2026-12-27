using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using TaskbarPop.Core;
using TaskbarPop.Settings;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

// 存檔失敗會寫 error.log。
[Collection(AppPaths.HomeVariable)]
public class SettingsWindowTests
{
    [Fact]
    public void Window_has_the_agreed_title_and_size() => Sta.Run(() =>
    {
        var window = new SettingsWindow();

        Assert.Equal("TaskbarPop 設定", window.Title);
        Assert.Equal((900.0, 640.0), (window.Width, window.Height));
        Assert.Equal((720.0, 520.0), (window.MinWidth, window.MinHeight));
        Assert.Equal(ResizeMode.CanResize, window.ResizeMode);
        Assert.Equal(WindowStartupLocation.CenterScreen, window.WindowStartupLocation);
#pragma warning disable WPF0001
        Assert.Equal(ThemeMode.System, window.ThemeMode);
#pragma warning restore WPF0001
    });

#pragma warning disable WPF0001
    [Fact]
    public void Saved_theme_is_used_and_follows_the_file_without_the_look_page() => Ui.Run(() =>
    {
        using var temp = new TempFolder();
        using var home = new TestHome(temp);
        var files = new SettingsFiles(
            temp.File("groups.json"), temp.File("settings.json"), temp.File("shortcuts"), temp.File("icons"), temp.File("TaskbarPop.exe"));
        File.WriteAllText(files.Settings, "{ \"theme\": \"light\" }");
        var window = new SettingsWindow(files, _ => Task.FromResult(PinState.Unknown));
        // 建構時不讀檔案。
        Assert.Equal(ThemeMode.System, window.ThemeMode);

        // 只建立視窗，不顯示出來。
        new WindowInteropHelper(window).EnsureHandle();
        try
        {
            Assert.Equal(ThemeMode.Light, window.ThemeMode);

            PopSettings.SaveTheme(files.Settings, ThemeChoice.Dark);
            Ui.Until(() => window.ThemeMode == ThemeMode.Dark, "換成深色");
            PopSettings.SaveTheme(files.Settings, ThemeChoice.System);
            Ui.Until(() => window.ThemeMode == ThemeMode.System, "換成跟隨系統");
        }
        finally
        {
            window.Close();
        }
    });

    // 換主題時 WPF 會重做整個視窗的範本，頁面會離開畫面再回來。
    [Fact]
    public void Preview_and_scrolling_survive_a_theme_change() => Ui.Run(() =>
    {
        using var temp = new TempFolder();
        using var home = new TestHome(temp);
        var files = new SettingsFiles(
            temp.File("groups.json"), temp.File("settings.json"), temp.File("shortcuts"), temp.File("icons"), temp.File("TaskbarPop.exe"));
        File.WriteAllText(files.Settings, "{ \"theme\": \"dark\" }");
        File.WriteAllText(files.Groups, """{ "groups": [ { "id": "dev", "items": [ { "name": "A", "path": "D:\\x\\a.exe" } ] } ] }""");
        // 放在螢幕外，不搶焦點。
        var window = new SettingsWindow(files, _ => Task.FromResult(PinState.Unknown))
        {
            ShowActivated = false,
            ShowInTaskbar = false,
            WindowStartupLocation = WindowStartupLocation.Manual,
            Left = -20000,
            Top = -20000,
        };
        window.Show();
        try
        {
            ((ListBox)window.FindName("Nav")).SelectedIndex = 1;
            var page = (LookPage)((ContentControl)window.FindName("PageHost")).Content;
            bool Opened() => page.Stage is { IsPlaying: false, View: { } view } && view.Items[0].Pose == Matrix.Identity;
            Ui.Until(Opened, "預覽播完");
            var options = (ScrollViewer)page.FindName("Options");
            options.ScrollToBottom();
            window.UpdateLayout();
            var bottom = options.VerticalOffset;
            Assert.InRange(bottom, 1, 1000);

            ((RadioButton)((Panel)page.FindName("Themes")).Children[1]).IsChecked = true;
            Ui.Wait(300);

            Assert.Equal(ThemeMode.Light, window.ThemeMode);
            Assert.Equal(bottom, options.VerticalOffset);
            Ui.Until(Opened, "換主題後預覽播完");

            ((RadioButton)((Panel)page.FindName("Feels")).Children[0]).IsChecked = true;
            Ui.Wait(300);

            Assert.Equal(bottom, options.VerticalOffset);
            Ui.Until(Opened, "換手感後預覽播完");
        }
        finally
        {
            window.Close();
        }
    });
#pragma warning restore WPF0001

    [Fact]
    public void Opening_again_without_a_group_keeps_the_selection() => Sta.Run(() =>
    {
        var window = new SettingsWindow();
        Assert.Null(window.SelectedGroupId);

        window.Reveal("dev");
        window.Reveal(null);
        Assert.Equal("dev", window.SelectedGroupId);

        window.Reveal("chat");
        Assert.Equal("chat", window.SelectedGroupId);
    });
}
