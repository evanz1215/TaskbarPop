using System.Windows;
using System.Windows.Input;
using TaskbarPop.Settings;

namespace TaskbarPop.Tests;

public class NameBoxTests
{
    private readonly List<string> _edits = [];
    private int _renames;

    private NameBox Create(string name)
    {
        var box = new NameBox { SavedName = name };
        box.Edited += (_, _) => _edits.Add(box.EditedName);
        box.Renamed += (_, _) => _renames++;
        return box;
    }

    private static void Focus(NameBox box, RoutedEvent change) =>
        box.RaiseEvent(new KeyboardFocusChangedEventArgs(Keyboard.PrimaryDevice, 0, null, null) { RoutedEvent = change });

    [Fact]
    public void Clearing_keeps_the_name_from_before_the_edit() => Sta.Run(() =>
    {
        var box = Create("開發");
        Assert.Equal("開發", box.Text);

        Focus(box, Keyboard.GotKeyboardFocusEvent);
        box.Text = "開";
        box.Text = "  ";
        Assert.Equal(["開", "開發"], _edits);

        Focus(box, Keyboard.LostKeyboardFocusEvent);
        Assert.Equal("開發", box.Text);
        Assert.Equal(0, _renames);
    });

    [Fact]
    public void Renaming_is_reported_once_after_leaving() => Sta.Run(() =>
    {
        var box = Create("開發");
        Focus(box, Keyboard.GotKeyboardFocusEvent);
        box.Text = " 工作 ";
        Assert.Equal(["工作"], _edits);
        Assert.Equal(0, _renames);

        Focus(box, Keyboard.LostKeyboardFocusEvent);
        Assert.Equal("工作", box.Text);
        Focus(box, Keyboard.GotKeyboardFocusEvent);
        Focus(box, Keyboard.LostKeyboardFocusEvent);
        Assert.Equal(1, _renames);
    });

    [Fact]
    public void Showing_another_name_is_not_an_edit() => Sta.Run(() =>
    {
        var box = Create("開發");

        box.Show("通訊");

        Assert.Equal(("通訊", "通訊"), (box.Text, box.EditedName));
        Assert.Empty(_edits);
    });

    [Fact]
    public void Text_still_being_composed_is_not_reported() => Sta.Run(() =>
    {
        var box = Create("開發");
        box.RaiseEvent(new TextCompositionEventArgs(Keyboard.PrimaryDevice, new TextComposition(InputManager.Current, box, "ㄍ"))
        {
            RoutedEvent = TextCompositionManager.PreviewTextInputStartEvent,
        });
        box.Text = "ㄍㄨㄥ";
        Assert.Empty(_edits);

        Focus(box, Keyboard.LostKeyboardFocusEvent);
        Assert.Equal(["ㄍㄨㄥ"], _edits);
    });
}
