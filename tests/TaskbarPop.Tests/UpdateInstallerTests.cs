using TaskbarPop.Update;

namespace TaskbarPop.Tests;

public class UpdateInstallerTests
{
    [Theory]
    [InlineData(true, true, true)]
    [InlineData(true, false, false)]
    [InlineData(false, true, false)]
    [InlineData(false, false, false)]
    public void Files_are_being_replaced_only_while_setup_runs_and_the_old_app_is_there(bool setupRuns, bool oldAppExists, bool expected)
    {
        using var temp = new TempFolder();
        var name = $"TaskbarPop-UnitTest-{Guid.NewGuid():N}";
        using var mutex = setupRuns ? new Mutex(false, name) : null;
        if (oldAppExists)
            Directory.CreateDirectory(temp.File("app-old"));

        Assert.Equal(expected, UpdateInstaller.IsReplacingFiles(name, temp.File("app-old")));
    }

    [Fact]
    public void Setup_runs_silently_in_the_updates_folder()
    {
        var start = UpdateInstaller.StartInfo(@"C:\a b\updates\x.exe", new UpdateFiles(@"C:\a b\updates", @"C:\a b\app-old"));

        Assert.Equal(@"C:\a b\updates\x.exe", start.FileName);
        Assert.Equal(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", @"/LOG=C:\a b\updates\install.log"], start.ArgumentList);
        Assert.Equal(@"C:\a b\updates", start.WorkingDirectory);
        Assert.False(start.UseShellExecute);
    }

    [Theory]
    [InlineData(1, false)]
    [InlineData(2, true)]
    [InlineData(3, true)]
    [InlineData(4, true)]
    [InlineData(5, false)]
    [InlineData(6, false)]
    public void Full_screen_states_of_windows(int state, bool expected) => Assert.Equal(expected, UpdateNative.IsFullScreen(state));

    [Theory]
    [InlineData(0x0, false)]
    [InlineData(0x1, false)]
    [InlineData(0x2, true)]
    [InlineData(0x4, true)]
    [InlineData(0x10001, true)]
    [InlineData(0x20001, false)]
    [InlineData(0x40001, true)]
    public void Network_costs_of_windows(int cost, bool expected) => Assert.Equal(expected, UpdateNative.IsMetered((uint)cost));

    [Fact]
    public void Only_own_files_that_are_not_needed_are_deleted()
    {
        using var temp = new TempFolder();
        string[] names =
        [
            "TaskbarPop-Setup-1.1.0.exe", "TaskbarPop-Setup-1.1.0.exe.part", "TaskbarPop-Setup-1.0.0.exe", "TaskbarPop-Setup-mine.exe",
            "install.log", "note.txt",
        ];
        foreach (var name in names)
            File.WriteAllText(temp.File(name), "");
        var files = new UpdateFiles(temp.Path, temp.File("app-old"));
        var state = new UpdateState { Status = UpdateStatus.InstallFailed, Manifest = new("1.1.0", 2_000_000, new string('a', 64), "AAAA") };
        string[] Left() => [.. Directory.GetFiles(temp.Path).Select(p => Path.GetFileName(p)).Order(StringComparer.Ordinal)];

        files.Tidy(state);
        Assert.Equal(["TaskbarPop-Setup-1.1.0.exe", "TaskbarPop-Setup-mine.exe", "install.log", "note.txt"], Left());

        files.Tidy(new UpdateState());
        Assert.Equal(["TaskbarPop-Setup-mine.exe", "note.txt"], Left());
    }
}
