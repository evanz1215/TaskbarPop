using Microsoft.Win32;
using TaskbarPop.Core;
using TaskbarPop.Settings;

namespace TaskbarPop.Tests;

// 監看失敗會寫 error.log。
[Collection(AppPaths.HomeVariable)]
public sealed class RegistryWatchTests : IDisposable
{
    private readonly TempFolder _temp = new();
    private readonly TestHome _home;
    private readonly string _root = $@"Software\TaskbarPop-test-{Guid.NewGuid():N}";
    private int _changes;

    public RegistryWatchTests() => _home = new TestHome(_temp);

    public void Dispose()
    {
        Registry.CurrentUser.DeleteSubKeyTree(_root, throwOnMissingSubKey: false);
        _home.Dispose();
        _temp.Dispose();
    }

    private string Target => $@"{_root}\A\B";

    private void Run(Action<RegistryWatch> test) => Ui.Run(() =>
    {
        using var watch = new RegistryWatch(Target, () => _changes++);
        test(watch);
        Assert.Equal("", TestHome.ErrorLog);
    });

    private static void Write(string key, int value)
    {
        using var opened = Registry.CurrentUser.CreateSubKey(key);
        opened.SetValue("x", value);
    }

    /// <summary>等到通知，而且之後沒有多的通知。</summary>
    private void Changes(int expected)
    {
        Ui.Until(() => _changes >= expected, $"第 {expected} 次通知", seconds: 2);
        Ui.Wait(400);
        Assert.Equal(expected, _changes);
    }

    [Fact]
    public void Changes_close_together_are_reported_once_and_later_ones_again()
    {
        Write(Target, 0);
        Run(_ =>
        {
            Ui.Wait(400);
            Assert.Equal(0, _changes);

            for (var i = 1; i <= 5; i++)
            {
                Write(Target, i);
                Ui.Wait(20);
            }
            Changes(1);
            Write(Target, 6);
            Changes(2);
        });
    }

    [Fact]
    public void Missing_key_is_reported_when_it_appears_but_other_keys_are_not() => Run(_ =>
    {
        Write($@"{_root}\Other", 1);
        Write($@"{_root}\A", 1);
        Write($@"{_root}\A\Other", 1);
        Ui.Wait(500);
        Assert.Equal(0, _changes);

        Write(Target, 1);
        Changes(1);
        Write(Target, 2);
        Changes(2);
    });

    [Fact]
    public void Deleted_key_is_reported_and_followed_when_it_comes_back()
    {
        Write(Target, 1);
        Run(_ =>
        {
            Registry.CurrentUser.DeleteSubKeyTree(_root);
            Changes(1);

            Write(Target, 2);
            Changes(2);
            Write(Target, 3);
            Changes(3);
        });
    }

    [Fact]
    public void Watching_creates_nothing() => Run(_ =>
    {
        Ui.Wait(100);
        using var root = Registry.CurrentUser.OpenSubKey(_root);
        Assert.Null(root);
    });

    [Fact]
    public void Nothing_is_reported_after_disposing()
    {
        Write(Target, 1);
        Run(watch =>
        {
            Write(Target, 2);
            Ui.Wait(50);
            watch.Dispose();
            Write(Target, 3);
            Ui.Wait(500);
            Assert.Equal(0, _changes);
        });
    }

    [Fact]
    public void Key_that_cannot_be_read_is_only_logged()
    {
        using (var key = Registry.CurrentUser.CreateSubKey(Target))
        {
            var access = key.GetAccessControl();
            access.AddAccessRule(new System.Security.AccessControl.RegistryAccessRule(
                System.Security.Principal.WindowsIdentity.GetCurrent().User!,
                System.Security.AccessControl.RegistryRights.QueryValues, System.Security.AccessControl.AccessControlType.Deny));
            key.SetAccessControl(access);
        }
        Ui.Run(() =>
        {
            using var watch = new RegistryWatch(Target, () => _changes++);
            Assert.Contains("System.Security.SecurityException", TestHome.ErrorLog);
        });
        Assert.Equal(0, _changes);
    }
}
