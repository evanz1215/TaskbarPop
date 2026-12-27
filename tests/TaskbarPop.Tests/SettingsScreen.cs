using System.Diagnostics;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Interop;
using System.Windows.Media;
using Microsoft.Win32;
using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.Settings;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

/// <summary>開在螢幕外、不會啟用的設定視窗；登錄用暫時的機碼。要在 Ui.Run 裡使用。</summary>
internal sealed class SettingsScreen : IDisposable
{
    private readonly string _root = $@"Software\TaskbarPop-test-{Guid.NewGuid():N}";
    private bool _activated;

    /// <param name="show">false 時只建立視窗，不顯示也不排版，裡面的控制項就拿不到焦點。</param>
    /// <param name="startBackground">有給時是沒有參數的啟動，還沒有 groups.json 就會出現歡迎畫面。</param>
    /// <param name="installed">歡迎畫面看到的已安裝的 App。</param>
    /// <param name="findPin">每個群組的釘選狀態不同時用，代替 pin。</param>
    public SettingsScreen(
        SettingsFiles files, PinState pin = PinState.NotPinned, bool show = true, double width = 900, double height = 640,
        Action? startBackground = null, Func<IReadOnlyList<PopItem>>? installed = null, Func<string, PinState>? findPin = null, FakePin? taskbar = null)
    {
        Window = new SettingsWindow(
            files, id => Task.FromResult(findPin?.Invoke(id) ?? pin), taskbar ?? new FakePin(),
            new AutoStart($@"{_root}\Run", $@"{_root}\StartupApproved\Run", @"C:\x\TaskbarPop.exe"),
            $@"{_root}\Taskband", $@"{_root}\Personalize", startBackground, installed, () => IsForeground,
            new UpdateActions(
                request => throw new InvalidOperationException($"不能送出 {request}"),
                (_, page) => throw new InvalidOperationException($"不能打開 {page}")))
        {
            ShowActivated = false,
            ShowInTaskbar = false,
            WindowStartupLocation = WindowStartupLocation.Manual,
            Left = -20000,
            Top = -20000,
            Width = width,
            Height = height,
        };
        Window.SourceInitialized += (_, _) => NativeMethods.PreventActivation(new WindowInteropHelper(Window).Handle);
        Window.Activated += (_, _) => _activated = true;
        if (show)
            Window.Show();
        else
            new WindowInteropHelper(Window).EnsureHandle();
    }

    public SettingsWindow Window { get; }

    /// <summary>讓視窗以為自己在前景。真的焦點仍然拿不到，只有 FocusManager 記的位置會變。</summary>
    public bool IsForeground { get; set; }

    /// <summary>正在顯示的歡迎畫面；沒有時是 null。</summary>
    public WelcomePage? Welcome => Find<ContentControl>("Overlay").Content as WelcomePage;

    public ListBox Nav => Find<ListBox>("Nav");

    public Button NoticeButton => Find<Button>("NoticeButton");

    /// <summary>正在顯示的提示；沒有時是 null。</summary>
    public string? Notice => Find<Border>("NoticeBar").Visibility == Visibility.Visible ? Find<TextBlock>("NoticeText").Text : null;

    public T Find<T>(string name) where T : class => (T)Window.FindName(name);

    /// <summary>切換到導覽的第幾頁。</summary>
    public T Go<T>(int page) where T : class
    {
        Nav.SelectedIndex = page;
        Window.UpdateLayout();
        return (T)Find<ContentControl>("PageHost").Content;
    }

    public GroupsPage Groups() => Go<GroupsPage>(0);

    public LookPage Look() => Go<LookPage>(1);

    public GeneralPage General() => Go<GeneralPage>(2);

    public void TurnOnAutoStart()
    {
        using var run = Registry.CurrentUser.CreateSubKey($@"{_root}\Run");
        run.SetValue("TaskbarPop", "x");
    }

    /// <summary>開機自動啟動的機碼；沒有時是 null。</summary>
    public object? AutoStartCommand
    {
        get
        {
            using var run = Registry.CurrentUser.OpenSubKey($@"{_root}\Run");
            return run?.GetValue("TaskbarPop");
        }
    }

    public void Dispose()
    {
        Window.CloseForExit();
        Registry.CurrentUser.DeleteSubKeyTree(_root, throwOnMissingSubKey: false);
        Assert.False(_activated, "視窗被啟用了");
    }

    /// <summary>剛寫好的捷徑可能正被防毒軟體或檔案總管打開，等它們放開再刪。超過 10 秒就照常失敗。</summary>
    public static void DeleteWhenFree(TempFolder folder)
    {
        var started = Stopwatch.StartNew();
        while (true)
        {
            try
            {
                folder.Dispose();
                return;
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException && started.Elapsed < TimeSpan.FromSeconds(10))
            {
                Thread.Sleep(50);
            }
        }
    }

    public static void Click(ButtonBase button) => button.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));

    public static IEnumerable<T> All<T>(DependencyObject root) where T : DependencyObject
    {
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(root); i++)
        {
            var child = VisualTreeHelper.GetChild(root, i);
            if (child is T found)
                yield return found;
            foreach (var deeper in All<T>(child))
                yield return deeper;
        }
    }

    /// <summary>
    /// 看得到、滑過會出現，以及輔助工具會讀到的所有文字，包括暫時藏起來的。
    /// 控制項範本自己的圖示與捲軸按鈕的名稱由 WPF 提供，不算。
    /// </summary>
    public static List<string> Words(FrameworkElement root)
    {
        root.UpdateLayout();
        var fromScrollBars = All<ScrollBar>(root).SelectMany(All<FrameworkElement>).ToHashSet();
        return
        [
            .. All<FrameworkElement>(root).Where(e => e is not Glyph && !fromScrollBars.Contains(e)).SelectMany(WordsOf)
                .Where(w => w.Trim().Any(c => !IsIcon(c))),
        ];
    }

    /// <summary>圖示字型用的私人使用區。</summary>
    private static bool IsIcon(char c) => c is >= '\uE000' and <= '\uF8FF';

    private static IEnumerable<string> WordsOf(FrameworkElement element)
    {
        yield return element switch
        {
            TextBlock text => text.Text,
            TextBox box => box.Text,
            ContentControl { Content: string content } => content,
            _ => "",
        };
        yield return element.ToolTip as string ?? "";
        yield return AutomationProperties.GetName(element);
        yield return AutomationProperties.GetHelpText(element);
        yield return AutomationProperties.GetItemStatus(element);
        if (UIElementAutomationPeer.CreatePeerForElement(element) is { } peer)
        {
            yield return peer.GetName();
            yield return peer.GetHelpText();
        }
        if (element is not ComboBox choices)
            yield break;
        // 下拉的內容打開才會產生。
        yield return choices.Text;
        foreach (var item in choices.Items)
            yield return item.ToString()!;
    }
}
