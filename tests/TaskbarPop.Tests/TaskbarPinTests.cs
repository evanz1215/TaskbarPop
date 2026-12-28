using Microsoft.Win32;
using TaskbarPop.Shell;

namespace TaskbarPop.Tests;

/// <summary>直接呼叫真的 Windows，但是只讀取狀態，不發出釘選請求。</summary>
public class TaskbarPinTests
{
    // GitHub 的主機是 Windows Server，不支援由程式釘選，所以那裡不跑這一個。
    [Fact]
    [Trait("Needs", "Windows 11")]
    public void Real_taskbar_can_be_asked_from_a_desktop_program() => Ui.Run(() =>
    {
        var taskbar = new TaskbarPin();

        Assert.True(taskbar.IsSupported);
        var pinned = taskbar.IsCurrentAppPinnedAsync();
        Ui.Until(() => pinned.IsCompleted, "查目前的程式有沒有釘選");
        Assert.Equal(TaskStatus.RanToCompletion, pinned.Status);
        // 測試程式沒有開始功能表的捷徑，也沒有釘選。
        Assert.False(pinned.Result);
        Assert.False(taskbar.IsAllowed);
    });

    [Theory]
    [InlineData(null, false)]
    [InlineData(0, false)]
    [InlineData(1, true)]
    public void Token_is_needed_only_when_windows_says_so(int? value, bool needed)
    {
        var path = $@"Software\TaskbarPop-test-{Guid.NewGuid():N}";
        Assert.False(TaskbarPin.NeedsToken(Registry.CurrentUser, path));
        try
        {
            using (var key = Registry.CurrentUser.CreateSubKey(path))
            {
                if (value is { } number)
                    key.SetValue("4096B239A7295B635C090E647E867B5707DA6AB6CB78340B01FE4E0C8F4953D4", number);
            }
            Assert.Equal(needed, TaskbarPin.NeedsToken(Registry.CurrentUser, path));
        }
        finally
        {
            Registry.CurrentUser.DeleteSubKeyTree(path);
        }
    }
}
