using TaskbarPop.Host;

namespace TaskbarPop.Tests;

public class InstanceNamesTests
{
    [Fact]
    public void Same_user_and_folder_share_one_name()
    {
        var names = InstanceNames.For("S-1-5-21-7", @"C:\Users\me\.taskbarpop");

        Assert.Matches(@"^TaskbarPop-S-1-5-21-7-[0-9a-f]{16}\z", names.Pipe);
        Assert.Equal($@"Local\{names.Pipe}", names.Mutex);
        Assert.Equal(names, InstanceNames.For("S-1-5-21-7", @"c:\users\ME\x\..\.taskbarpop\"));
    }

    [Fact]
    public void Settings_window_has_its_own_name()
    {
        var names = InstanceNames.For("S-1-5-21-7", @"C:\a", InstanceNames.SettingsProgram);

        Assert.Matches(@"^TaskbarPop\.Settings-S-1-5-21-7-[0-9a-f]{16}\z", names.Pipe);
        Assert.Equal($@"Local\{names.Pipe}", names.Mutex);
        Assert.NotEqual(InstanceNames.For("S-1-5-21-7", @"C:\a").Pipe, names.Pipe);
    }

    [Fact]
    public void Another_user_or_folder_gets_another_name()
    {
        var names = InstanceNames.For("S-1-5-21-7", @"C:\a");

        Assert.NotEqual(names.Pipe, InstanceNames.For("S-1-5-21-7", @"C:\b").Pipe);
        Assert.NotEqual(names.Pipe, InstanceNames.For("S-1-5-21-8", @"C:\a").Pipe);
    }
}
