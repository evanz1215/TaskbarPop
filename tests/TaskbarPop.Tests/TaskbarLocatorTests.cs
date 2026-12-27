using System.Reflection;
using System.Windows;
using TaskbarPop.Shell;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

public class TaskbarLocatorTests
{
    private static readonly TimeSpan Long = TimeSpan.FromSeconds(30);

    private static Task<PinState> StateFor(int taskbars, params Rect[] buttons) =>
        TaskbarLocator.PinStateAsync(() => new TaskbarSearch(taskbars, buttons), Long);

    [Fact]
    public async Task Button_on_the_taskbar_means_pinned()
    {
        Assert.Equal(PinState.Pinned, await StateFor(2, new Rect(0, 0, 40, 40)));
        // 捲到看不見的按鈕也是釘選的。
        Assert.Equal(PinState.Pinned, await StateFor(1, Rect.Empty));
        Assert.Equal(PinState.NotPinned, await StateFor(1));
    }

    [Fact]
    public async Task Missing_taskbar_error_and_timeout_are_unknown()
    {
        using var never = new ManualResetEventSlim();

        Assert.Equal(PinState.Unknown, await StateFor(0));
        Assert.Equal(PinState.Unknown, await TaskbarLocator.PinStateAsync(() => throw new InvalidOperationException(), Long));
        Assert.Equal(PinState.Unknown, await TaskbarLocator.PinStateAsync(() =>
        {
            never.Wait(Long);
            return new TaskbarSearch(1, [new Rect(0, 0, 40, 40)]);
        }, TimeSpan.FromMilliseconds(50)));
        never.Set();
    }

    [Fact]
    public async Task Group_that_was_never_pinned_is_not_pinned()
    {
        // 直接查真的工作列，但是不用正式的 2 秒上限：電腦忙的時候會逾時，那樣是「不知道」。
        var find = typeof(TaskbarLocator).GetMethod("FindButtons", BindingFlags.Static | BindingFlags.NonPublic)!
            .CreateDelegate<Func<string, TaskbarSearch>>();
        var id = ShortcutWriter.AppUserModelIdFor($"g-{Guid.NewGuid():N}");

        Assert.Equal(PinState.NotPinned, await TaskbarLocator.PinStateAsync(() => find(id), Long));
    }
}
