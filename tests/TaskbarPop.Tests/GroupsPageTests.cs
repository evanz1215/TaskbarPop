using System.Reflection;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Peers;
using System.Windows.Automation.Provider;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using TaskbarPop.Core;
using TaskbarPop.Settings;
using TaskbarPop.Shell;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

// 存檔失敗會寫 error.log。
[Collection(AppPaths.HomeVariable)]
public sealed class GroupsPageTests : IDisposable
{
    private readonly TempFolder _temp = new();
    private readonly TestHome _home;
    private readonly SettingsFiles _files;
    private readonly List<string> _notices = [];
    private Func<IReadOnlyList<string>> _choose = () => [];
    private string? _image;

    public GroupsPageTests()
    {
        _home = new TestHome(_temp);
        _files = new SettingsFiles(
            _temp.File("groups.json"), _temp.File("settings.json"), _temp.File("shortcuts"), _temp.File("icons"), _temp.File("TaskbarPop.exe"));
    }

    public void Dispose()
    {
        _home.Dispose();
        _temp.Dispose();
    }

    private void Run(int apps, Action<GroupsPage, GroupsSession> test) => Ui.Run(() =>
    {
        var document = GroupDocument.Load(_files.Groups);
        var id = document.AddGroup("開發")!;
        for (var i = 1; i <= apps; i++)
            document.AddItem(id, new PopItem($"App{i}", null, $@"D:\x\{i}.exe"));
        document.Save();
        var session = new GroupsSession(_files, _ => Task.FromResult(PinState.Unknown));
        session.Open();
        session.Noticed += n => _notices.Add(n.Text);
        var page = new GroupsPage(session, _files, new AppIcons(new StaThread("測試")), new LiveTexts()) { ChooseFiles = _ => _choose(), ChooseImage = _ => _image };
        page.Noticed += n => _notices.Add(n.Text);
        page.Measure(new Size(680, 560));
        page.Arrange(new Rect(0, 0, 680, 560));
        page.UpdateLayout();
        try { test(page, session); }
        finally { session.Close(); }
    });

    private static IEnumerable<T> All<T>(DependencyObject root) where T : DependencyObject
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

    private static T Named<T>(GroupsPage page, string name) where T : class => (T)page.FindName(name);

    private static List<NameBox> ItemNames(GroupsPage page)
    {
        page.UpdateLayout();
        return [.. All<NameBox>(Named<ItemsControl>(page, "ItemList"))];
    }

    private static void Raise(UIElement target, RoutedEvent routedEvent, IDataObject data)
    {
        // 沒有公開的建構式，只有這裡需要假裝有檔案放進來。
        var e = (DragEventArgs)typeof(DragEventArgs).GetConstructors(BindingFlags.Instance | BindingFlags.NonPublic).Single()
            .Invoke([data, DragDropKeyStates.None, DragDropEffects.All, target, new Point(50, 50)]);
        e.RoutedEvent = routedEvent;
        target.RaiseEvent(e);
        Assert.True(e.Handled);
    }

    [Fact]
    public void Dropped_files_are_added_even_on_a_name_box() => Run(1, (page, session) =>
    {
        var files = new DataObject(DataFormats.FileDrop, new[] { @"D:\x\MyApp.exe" });
        var hint = Named<Grid>(page, "DropHint");
        var box = ItemNames(page)[0];

        Raise(box, DragDrop.PreviewDragOverEvent, files);
        Assert.Equal(Visibility.Visible, hint.Visibility);
        Raise(box, DragDrop.PreviewDropEvent, files);

        Assert.Equal(Visibility.Collapsed, hint.Visibility);
        Assert.Equal(new PopItem("MyApp", null, @"D:\x\MyApp.exe"), session.Selected!.Items[1]);
        Assert.Equal(["App1", "MyApp"], ItemNames(page).Select(b => b.Text));
    });

    [Fact]
    public void Renaming_updates_the_labels_but_a_replaced_row_no_longer_counts() => Run(2, (page, session) =>
    {
        var old = ItemNames(page);
        old[0].Text = "改名";
        Assert.Equal(["改名", "App2"], session.Selected!.Items.Select(i => i.Name));
        Assert.Equal("移除「改名」", ((ItemRow)old[0].DataContext).RemoveLabel);

        session.RemoveItem(0);
        old[0].Text = "太晚了";

        Assert.Equal(["App2"], session.Selected!.Items.Select(i => i.Name));
    });

    private static List<ToggleButton> Shields(GroupsPage page)
    {
        page.UpdateLayout();
        return [.. All<ToggleButton>(Named<ItemsControl>(page, "ItemList"))];
    }

    [Fact]
    public void Shield_switches_always_running_as_administrator() => Run(2, (page, session) =>
    {
        var shield = Shields(page)[1];
        Ui.Until(() => shield.Visibility == Visibility.Visible, "查完能不能用系統管理員身分");
        Assert.False(shield.IsChecked);
        Assert.Equal("永遠以系統管理員身分執行「App2」", AutomationProperties.GetName(shield));
        Assert.Equal("永遠以系統管理員身分執行", shield.ToolTip);

        // 和朗讀程式一樣切換；滑鼠點擊改的也是同一個勾選。
        var peer = (IToggleProvider)new ToggleButtonAutomationPeer(shield).GetPattern(PatternInterface.Toggle);
        peer.Toggle();

        Assert.Equal([false, true], session.Selected!.Items.Select(i => i.IsAdmin));
        Assert.True(shield.IsChecked);
        Assert.Same(shield, Shields(page)[1]);

        peer.Toggle();
        Assert.Equal([false, false], session.Selected!.Items.Select(i => i.IsAdmin));
        Assert.False(shield.IsChecked);
    });

    [Fact]
    public void Shield_is_hidden_for_files_unless_it_is_already_on() => Run(0, (page, session) =>
    {
        session.AddApps([new PopItem("網站", null, "https://example.com"), new PopItem("文件", null, @"D:\x\a.txt")]);
        session.SetAdmin(1, true);
        session.SaveNow();
        session.MoveItem(0, 1);

        var shields = Shields(page);
        Ui.Settle();
        Assert.Equal([Visibility.Visible, Visibility.Hidden], shields.Select(s => s.Visibility));
        Assert.Equal([true, false], shields.Select(s => s.IsChecked == true));
    });

    [Fact]
    public void Group_name_follows_the_list_while_typing() => Run(1, (page, session) =>
    {
        Named<NameBox>(page, "GroupName").Text = "工作";

        Assert.Equal("工作", session.Selected!.Name);
        Assert.Equal("工作", ((GroupRow)Named<ListBox>(page, "GroupList").SelectedItem).Name);
    });

    [Fact]
    public void Name_that_is_too_long_goes_back_to_the_saved_one() => Run(1, (page, session) =>
    {
        var box = Named<NameBox>(page, "GroupName");
        box.Text = new string('長', 40);
        Assert.Empty(_notices);

        // 輔助工具直接填值時不受 MaxLength 限制；這時欄位沒有焦點，等不到離開。
        box.Text = new string('長', 41);

        Assert.Equal(new string('長', 40), box.Text);
        Assert.Equal(new string('長', 40), session.Selected!.Name);
        Assert.Equal(new string('長', 40), ((GroupRow)Named<ListBox>(page, "GroupList").SelectedItem).Name);
        Assert.Equal(["名稱最多 40 個字。"], _notices);
    });

    [Fact]
    public void Long_name_from_the_file_stays_until_it_is_edited()
    {
        var name = new string('長', 45);
        File.WriteAllText(_files.Groups, $$"""{ "groups": [ { "id": "old", "name": "{{name}}", "items": [] } ] }""");
        Run(0, (page, session) =>
        {
            var box = Named<NameBox>(page, "GroupName");
            box.RaiseEvent(new KeyboardFocusChangedEventArgs(Keyboard.PrimaryDevice, 0, null, null) { RoutedEvent = Keyboard.LostKeyboardFocusEvent });
            Assert.Equal((name, name), (box.Text, session.Selected!.Name));
            Assert.Empty(_notices);

            box.Text = name[1..];

            Assert.Equal((name, name), (box.Text, session.Selected!.Name));
            Assert.Equal(["名稱最多 40 個字。"], _notices);
        });
    }

    private static void Click(Button button) => button.RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));

    [Fact]
    public void Browsed_files_go_to_the_group_whose_button_was_pressed() => Run(1, (page, session) =>
    {
        _choose = () =>
        {
            Assert.True(page.IsBrowsing);
            // 對話框開著時又選到別的群組。
            session.AddGroup();
            return [@"D:\x\MyApp.exe"];
        };

        Click(Named<Button>(page, "Browse"));

        Assert.False(page.IsBrowsing);
        Assert.Equal([("開發", "App1,MyApp"), ("新群組", "")], session.Groups.Select(g => (g.Name, string.Join(",", g.Items.Select(i => i.Name)))));
        Assert.Empty(_notices);
    });

    [Fact]
    public void Browsed_files_are_dropped_when_the_group_is_gone() => Run(1, (page, session) =>
    {
        _choose = () =>
        {
            session.AddGroup();
            session.Select(session.Groups[0].Id);
            session.RemoveGroup();
            return [@"D:\x\MyApp.exe"];
        };

        Click(Named<Button>(page, "Browse"));

        Assert.Equal([("新群組", 0)], session.Groups.Select(g => (g.Name, g.Items.Count)));
        Assert.Equal("找不到「開發」，檔案沒有加入。", _notices[^1]);
    });

    [Fact]
    public void Group_tile_is_as_dark_as_the_taskbar_icon() => Run(1, (page, _) =>
    {
        var tile = All<Border>(Named<ListBox>(page, "GroupList")).Single(b => b.Name == "Tile");
        var icon = GroupIcon.Render([], 32);

        Assert.Equal(TestImages.At(icon, 16, 16), ((SolidColorBrush)tile.Background).Color);
    });

    private static void Choose(ContextMenu menu, int index) =>
        ((MenuItem)menu.Items[index]!).RaiseEvent(new RoutedEventArgs(MenuItem.ClickEvent));

    [Fact]
    public void App_and_group_icons_can_be_changed_and_restored() => Run(2, (page, session) =>
    {
        File.WriteAllBytes(_temp.File("red.png"), Raster.EncodePng(TestImages.Solid(Colors.Red, 64)));
        _image = _temp.File("red.png");
        var tile = All<Border>(Named<ListBox>(page, "GroupList")).Single(b => b.Name == "Tile");
        Assert.Equal(Visibility.Visible, tile.Visibility);

        var menu = page.IconMenu(session.Selected!, session.Selected!.Items[1], 1);
        Assert.False(((MenuItem)menu.Items[1]!).IsEnabled);
        var names = ItemNames(page);
        Choose(menu, 0);
        Ui.Until(() => session.Selected!.Items[1].Icon is not null, "換 App 的圖示");
        // 各列沒有重做，正在打字的欄位才不會失去焦點。
        Assert.Equal(names, ItemNames(page));
        Assert.Null(session.Selected!.Items[0].Icon);
        page.UpdateLayout();
        var icon = All<IconImage>(Named<ItemsControl>(page, "ItemList")).ElementAt(1);
        Ui.Until(() => icon.Source is not null, "圖示載入");
        Assert.Equal(Colors.Red, TestImages.At((System.Windows.Media.Imaging.BitmapSource)icon.Source, 24, 24));

        Choose(page.IconMenu(session.Selected!, null, 0), 0);
        Ui.Until(() => session.Selected!.Icon is not null, "換群組的圖示");
        page.UpdateLayout();
        foreach (var part in new DependencyObject[] { Named<ListBox>(page, "GroupList"), Named<Button>(page, "GroupIconButton") })
            Ui.Until(() => All<Border>(part).Single(b => b.Name == "Tile").Visibility == Visibility.Collapsed, "只顯示自訂的圖");

        menu = page.IconMenu(session.Selected!, session.Selected!.Items[1], 1);
        Assert.True(((MenuItem)menu.Items[1]!).IsEnabled);
        Choose(menu, 1);
        Choose(page.IconMenu(session.Selected!, null, 0), 1);
        Assert.Null(session.Selected!.Items[1].Icon);
        Assert.Null(session.Selected!.Icon);
        Assert.Empty(_notices);
    });

    [Fact]
    public void Canceling_or_choosing_something_else_than_an_image_keeps_the_icon() => Run(1, (page, session) =>
    {
        Choose(page.IconMenu(session.Selected!, null, 0), 0);
        Assert.False(page.IsBrowsing);
        File.WriteAllText(_temp.File("note.png"), "不是圖片");
        _image = _temp.File("note.png");

        Choose(page.IconMenu(session.Selected!, null, 0), 0);
        Ui.Until(() => _notices.Count > 0, "提示");

        Assert.Equal(["無法使用「note.png」，圖示沒有改變。"], _notices);
        Assert.Null(session.Selected!.Icon);
        Assert.False(Directory.Exists(AppPaths.CustomIconsFolder));
    });

    [Fact]
    public void Only_pale_icons_are_marked() => Run(1, (page, session) =>
    {
        ShellIconTests.WriteIco(_temp.File("white.ico"), TestImages.Solid(Colors.White, 256));
        session.AddFiles([_temp.File("white.ico")]);
        page.UpdateLayout();
        var icons = All<IconImage>(Named<ItemsControl>(page, "ItemList")).ToList();

        Ui.Until(() => icons.All(i => i.Source is not null), "圖示載入");

        Assert.Equal([false, true], icons.Select(i => i.IsPale));
    });

    [Theory]
    [InlineData(0, true, "0／12")]
    [InlineData(11, true, "11／12")]
    [InlineData(12, false, "已經放滿 12 個")]
    public void Adding_stops_at_twelve(int apps, bool canAdd, string count) => Run(apps, (page, _) =>
    {
        Assert.Equal(canAdd, Named<Button>(page, "AddApp").IsEnabled);
        Assert.Equal(canAdd, Named<Button>(page, "Browse").IsEnabled);
        Assert.Equal(count, Named<TextBlock>(page, "Count").Text);
        Assert.Equal(apps == 0 ? Visibility.Visible : Visibility.Collapsed, Named<StackPanel>(page, "NoItems").Visibility);
    });

    [Theory]
    [InlineData(-30, 0)]
    [InlineData(20, 0)]
    [InlineData(22, 1)]
    [InlineData(62, 1)]
    [InlineData(64, 2)]
    [InlineData(500, 3)]
    public void Drag_lands_in_the_nearest_gap(double y, int gap) => Assert.Equal(gap, RowDrag.GapAt(y, 42, 3));

    [Theory]
    [InlineData(1, 0, 0)]
    [InlineData(1, 1, 1)]
    [InlineData(1, 2, 1)]
    [InlineData(1, 3, 2)]
    public void Gap_after_the_dragged_row_moves_up_by_one(int from, int gap, int target) => Assert.Equal(target, RowDrag.Target(from, gap));
}
