using System.Windows;
using System.Windows.Media;
using Microsoft.Win32;
using TaskbarPop.Core;

namespace TaskbarPop.UI;

internal sealed record PopPalette(Color Plate, Color Edge, Color Text, Color Hover)
{
    public static readonly PopPalette Dark = new(Gray(0x2C), Gray(0x4A), Gray(0xFF), Gray(0x3D));
    public static readonly PopPalette Light = new(Gray(0xFB), Gray(0xC9), Gray(0x1B), Gray(0xE6));

    private static Color Gray(byte value) => Color.FromRgb(value, value, value);
}

internal sealed record PopTheme(bool IsLight, Color Accent)
{
    /// <summary>Windows 記錄深淺色的機碼，在 HKEY_CURRENT_USER 底下。</summary>
    public const string PersonalizeKey = @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

    public PopPalette Palette => IsLight ? PopPalette.Light : PopPalette.Dark;

    /// <summary>白色圖示一律配深色，淺色模式下才看得清楚。</summary>
    public PopPalette PaletteFor(bool paleIcon) => paleIcon ? PopPalette.Dark : Palette;

    /// <summary>強調色不管選哪個主題都跟系統。</summary>
    /// <param name="themeKey">跟隨系統時要讀的機碼，測試才不會動到真的設定。</param>
    public static PopTheme Current(ThemeChoice choice, string themeKey = PersonalizeKey) =>
        new(IsLightFor(choice, () => ThemeValue(themeKey, "SystemUsesLightTheme")), SystemColors.AccentColor);

    /// <summary>設定視窗這種一般視窗是不是深色。跟隨系統時看的是 App 的深淺色，和工作列的分開；沒有設定過時是淺色。</summary>
    public static bool IsDarkWindow(ThemeChoice choice, string themeKey) => choice switch
    {
        ThemeChoice.Light => false,
        ThemeChoice.Dark => true,
        _ => ThemeValue(themeKey, "AppsUseLightTheme") is 0,
    };

    /// <param name="systemValue">讀 Windows 目前的設定；只有跟隨系統時才會呼叫。</param>
    internal static bool IsLightFor(ThemeChoice choice, Func<object?> systemValue) => choice switch
    {
        ThemeChoice.Light => true,
        ThemeChoice.Dark => false,
        _ => IsLightValue(systemValue()),
    };

    private static object? ThemeValue(string themeKey, string name)
    {
        using var key = Registry.CurrentUser.OpenSubKey(themeKey);
        return key?.GetValue(name);
    }

    internal static bool IsLightValue(object? registryValue) => registryValue is 1;

    public static double IconSize(PopStyle style) => style == PopStyle.Bare ? 42 : 32;

    /// <summary>扇形底板的寬度；圖示 32，上下各留 12。</summary>
    public const double PlateWidth = 56;
}
