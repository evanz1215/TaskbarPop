using Microsoft.Win32;
using TaskbarPop.Core;
using TaskbarPop.Host;

namespace TaskbarPop.Tests;

// 會改 TASKBARPOP_HOME，不能和其他用到它的測試同時跑。
[Collection(AppPaths.HomeVariable)]
public sealed class AutoStartTests : IDisposable
{
    private readonly string _root = $@"Software\TaskbarPop-test-{Guid.NewGuid():N}";
    private readonly string? _before = Environment.GetEnvironmentVariable(AppPaths.HomeVariable);

    public AutoStartTests() => Environment.SetEnvironmentVariable(AppPaths.HomeVariable, null);

    public void Dispose()
    {
        Environment.SetEnvironmentVariable(AppPaths.HomeVariable, _before);
        Registry.CurrentUser.DeleteSubKeyTree(_root, throwOnMissingSubKey: false);
    }

    private string RunKey => $@"{_root}\Run";
    private string ApprovedKey => $@"{_root}\Approved";

    private AutoStart Create() => new(RunKey, ApprovedKey, @"C:\Program Files\TaskbarPop\TaskbarPop.exe");

    private static object? Read(string key)
    {
        using var opened = Registry.CurrentUser.OpenSubKey(key);
        return opened?.GetValue("TaskbarPop");
    }

    private static void Write(string key, object value)
    {
        using var opened = Registry.CurrentUser.CreateSubKey(key);
        opened.SetValue("TaskbarPop", value);
    }

    [Fact]
    public void Turning_on_writes_the_command_and_turning_off_removes_it()
    {
        var autoStart = Create();
        Assert.False(autoStart.IsOn);

        autoStart.TurnOn();
        Assert.True(autoStart.IsOn);
        Assert.Equal("\"C:\\Program Files\\TaskbarPop\\TaskbarPop.exe\" --background", Read(RunKey));

        Write(ApprovedKey, new byte[] { 2, 0, 0, 0 });
        autoStart.TurnOff();
        Assert.False(autoStart.IsOn);
        Assert.Null(Read(RunKey));
        Assert.Null(Read(ApprovedKey));

        autoStart.TurnOff();
        Assert.False(autoStart.IsOn);
    }

    [Fact]
    public void Only_the_entry_of_this_program_is_removed()
    {
        var other = "\"D:\\TaskbarPop.exe\" --background";
        Write(RunKey, other);
        Write(ApprovedKey, new byte[] { 3, 0, 0, 0 });
        Create().RemoveOwn();
        Assert.Equal(other, Read(RunKey));
        Assert.Equal(new byte[] { 3, 0, 0, 0 }, Read(ApprovedKey));

        Write(RunKey, "\"c:\\program files\\taskbarpop\\TaskbarPop.exe\" --background");
        Create().RemoveOwn();
        Assert.Null(Read(RunKey));
        Assert.Null(Read(ApprovedKey));
    }

    [Theory]
    [InlineData(2, true)]
    [InlineData(6, true)]
    [InlineData(3, false)]
    [InlineData(7, false)]
    public void Windows_can_disable_the_entry(byte mark, bool on)
    {
        Write(RunKey, "x");
        Write(ApprovedKey, new byte[] { mark, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8 });

        Assert.Equal(on, Create().IsOn);
    }

    [Fact]
    public void Turning_on_again_clears_the_disabled_mark_and_nothing_else()
    {
        Write(RunKey, "x");
        Write(ApprovedKey, new byte[] { 3, 0, 0, 0 });
        using (var approved = Registry.CurrentUser.CreateSubKey(ApprovedKey))
            approved.SetValue("Other", new byte[] { 3 });
        var autoStart = Create();
        Assert.False(autoStart.IsOn);

        autoStart.TurnOn();

        Assert.True(autoStart.IsOn);
        Assert.Null(Read(ApprovedKey));
        using var after = Registry.CurrentUser.OpenSubKey(ApprovedKey)!;
        Assert.Equal(["Other"], after.GetValueNames());
    }

    [Fact]
    public void A_custom_home_cannot_change_anything()
    {
        Assert.True(AutoStart.CanChange);
        Write(RunKey, "x");

        Environment.SetEnvironmentVariable(AppPaths.HomeVariable, @"C:\somewhere");

        Assert.False(AutoStart.CanChange);
        Assert.Throws<InvalidOperationException>(() => Create().TurnOn());
        Assert.Throws<InvalidOperationException>(() => Create().TurnOff());
        Assert.Equal("x", Read(RunKey));
    }
}
