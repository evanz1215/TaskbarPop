using System.Windows.Media;
using Microsoft.Win32;
using TaskbarPop.Core;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

public class PopThemeTests
{
    [Fact]
    public void Only_registry_value_one_means_light()
    {
        Assert.True(PopTheme.IsLightValue(1));
        Assert.False(PopTheme.IsLightValue(0));
        Assert.False(PopTheme.IsLightValue(null));
        Assert.False(PopTheme.IsLightValue("1"));
    }

    [Theory]
    [InlineData(1, true)]
    [InlineData(0, false)]
    [InlineData(null, false)]
    public void Only_following_the_system_reads_the_registry(object? value, bool expected)
    {
        Assert.Equal(expected, PopTheme.IsLightFor(ThemeChoice.System, () => value));
        Assert.True(PopTheme.IsLightFor(ThemeChoice.Light, () => throw new InvalidOperationException("不該讀登錄")));
        Assert.False(PopTheme.IsLightFor(ThemeChoice.Dark, () => throw new InvalidOperationException("不該讀登錄")));
    }

    [Theory]
    [InlineData(0, true)]
    [InlineData(1, false)]
    [InlineData(null, false)]
    public void Settings_window_follows_the_app_theme_not_the_taskbar(int? apps, bool dark)
    {
        var path = $@"Software\TaskbarPop-test-{Guid.NewGuid():N}";
        try
        {
            using (var key = Registry.CurrentUser.CreateSubKey(path))
            {
                key.SetValue("SystemUsesLightTheme", dark ? 1 : 0);
                if (apps is { } value)
                    key.SetValue("AppsUseLightTheme", value);
            }
            Assert.Equal(dark, PopTheme.IsDarkWindow(ThemeChoice.System, path));
            Assert.True(PopTheme.IsDarkWindow(ThemeChoice.Dark, path));
            Assert.False(PopTheme.IsDarkWindow(ThemeChoice.Light, path));
        }
        finally
        {
            Registry.CurrentUser.DeleteSubKeyTree(path);
        }
    }

    [Fact]
    public void Current_theme_follows_the_choice_and_keeps_the_system_accent()
    {
        var system = Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "SystemUsesLightTheme", null) is 1;
        var accent = System.Windows.SystemColors.AccentColor;

        Assert.Equal(new PopTheme(true, accent), PopTheme.Current(ThemeChoice.Light));
        Assert.Equal(new PopTheme(false, accent), PopTheme.Current(ThemeChoice.Dark));
        Assert.Equal(new PopTheme(system, accent), PopTheme.Current(ThemeChoice.System));
    }

    [Fact]
    public void Pale_icons_get_dark_colours_even_in_light_mode()
    {
        var light = new PopTheme(true, Colors.Blue);

        Assert.Equal(Color.FromRgb(0xFB, 0xFB, 0xFB), light.PaletteFor(paleIcon: false).Plate);
        Assert.Equal(Color.FromRgb(0x2C, 0x2C, 0x2C), light.PaletteFor(paleIcon: true).Plate);
        Assert.Equal(Color.FromRgb(0x2C, 0x2C, 0x2C), new PopTheme(false, Colors.Blue).PaletteFor(paleIcon: false).Plate);
    }
}
