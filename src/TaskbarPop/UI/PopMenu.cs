using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using TaskbarPop.Core;

namespace TaskbarPop.UI;

/// <summary>展開的群組與右下角圖示的右鍵選單，外觀相同。</summary>
internal static class PopMenu
{
    private static readonly (PopStyle Style, Func<Texts, string> Text)[] Choices =
        [(PopStyle.Circle, t => t.StyleCircle), (PopStyle.Fan, t => t.StyleFan), (PopStyle.Bare, t => t.StyleBare)];

    /// <summary>切換風格與打開設定。</summary>
    public static ContextMenu Create(PopStyle current, PopTheme theme, Action<PopStyle> chosen, Action settings)
    {
        var (menu, styles) = CreateEmpty(theme, hasChecks: true);
        var labels = new List<(MenuItem Item, Func<Texts, string> Text)>();
        foreach (var (style, text) in Choices)
        {
            var item = new MenuItem
            {
                IsCheckable = true,
                IsChecked = style == current,
                Style = (Style)styles["Item"],
            };
            // 用 Checked 而不是 Click：輔助工具切換勾選時不會觸發 Click。
            item.Checked += (_, _) =>
            {
                if (style == current)
                    return;
                menu.IsOpen = false;
                chosen(style);
            };
            // 可以勾選的項目再點一次會取消勾選，但風格一定要有一個。
            item.Unchecked += (_, _) =>
            {
                item.IsChecked = true;
                menu.IsOpen = false;
            };
            menu.Items.Add(item);
            labels.Add((item, text));
        }
        menu.Items.Add(new Separator { Style = (Style)styles["Line"] });
        labels.Add((AddCommand(menu, styles, settings), t => t.SettingsCommand));
        Label(Texts.Current);
        // 選單在展開群組時就建好了，打開時才重讀語言，展開才不會多讀一次設定。
        menu.Opened += (_, _) => Label(Texts.Reload());
        return menu;

        void Label(Texts texts)
        {
            UseFont(menu, texts);
            foreach (var (item, text) in labels)
                item.Header = text(texts);
        }
    }

    /// <summary>右下角圖示的選單，每次打開都重新建立。</summary>
    public static ContextMenu CreateForTray(PopTheme theme, Action settings, Action exit)
    {
        var (menu, styles) = CreateEmpty(theme, hasChecks: false);
        var texts = Texts.Reload();
        UseFont(menu, texts);
        AddCommand(menu, styles, settings).Header = texts.SettingsCommand;
        AddCommand(menu, styles, exit).Header = texts.ExitCommand;
        return menu;
    }

    /// <summary>選單的項目跟著選單的字型。</summary>
    private static void UseFont(ContextMenu menu, Texts texts)
    {
        if (Languages.FontFor(texts) is { } name)
            menu.FontFamily = new FontFamily(name);
        else
            menu.ClearValue(Control.FontFamilyProperty);
    }

    /// <param name="hasChecks">有項目可以打勾時，沒打勾的也要留空位，文字才會對齊。</param>
    private static (ContextMenu Menu, ResourceDictionary Styles) CreateEmpty(PopTheme theme, bool hasChecks)
    {
        var styles = (ResourceDictionary)Application.LoadComponent(
            new Uri("/TaskbarPop;component/UI/PopMenu.xaml", UriKind.Relative));
        var menu = new ContextMenu();
        menu.Resources["PopPlate"] = new SolidColorBrush(theme.Palette.Plate);
        menu.Resources["PopEdge"] = new SolidColorBrush(theme.Palette.Edge);
        menu.Resources["PopText"] = new SolidColorBrush(theme.Palette.Text);
        menu.Resources["PopHover"] = new SolidColorBrush(theme.Palette.Hover);
        menu.Resources["PopNoCheck"] = hasChecks ? Visibility.Hidden : Visibility.Collapsed;
        menu.Style = (Style)styles["Menu"];
        return (menu, styles);
    }

    private static MenuItem AddCommand(ContextMenu menu, ResourceDictionary styles, Action clicked)
    {
        var item = new MenuItem { Style = (Style)styles["Item"] };
        item.Click += (_, _) => clicked();
        menu.Items.Add(item);
        return item;
    }
}
