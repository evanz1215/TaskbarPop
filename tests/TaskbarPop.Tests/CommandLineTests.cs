using TaskbarPop.Host;

namespace TaskbarPop.Tests;

public class CommandLineTests
{
    private static CommandLine Parse(string text) =>
        CommandLine.Parse(text.Split(' ', StringSplitOptions.RemoveEmptyEntries));

    [Theory]
    [InlineData("--install", true)]
    [InlineData("--no-open", false)]
    [InlineData("--install --no-open", false)]
    [InlineData("--no-open --install", false)]
    public void Install_can_leave_the_folder_closed(string text, bool openFolder) =>
        Assert.Equal(new CommandLine(CommandKind.Install, null, openFolder), Parse(text));

    [Fact]
    public void Nothing_starts_the_program() => Assert.Equal(new CommandLine(CommandKind.Start), Parse(""));

    [Fact]
    public void Starting_without_groups_leaves_the_background_program_to_the_welcome_page()
    {
        using var temp = new TempFolder();
        var steps = new List<string>();
        void StartBackground() => steps.Add("background");
        int Open(Action? welcome)
        {
            steps.Add(welcome is null ? "settings" : "welcome");
            welcome?.Invoke();
            return 7;
        }

        Assert.Equal(7, Program.Start(temp.File("groups.json"), StartBackground, Open));
        Assert.Equal(["welcome", "background"], steps);
        Assert.Empty(Directory.GetFileSystemEntries(temp.Path));

        steps.Clear();
        File.WriteAllText(temp.File("groups.json"), "{");
        Assert.Equal(7, Program.Start(temp.File("groups.json"), StartBackground, Open));
        Assert.Equal(["background", "settings"], steps);
    }

    [Fact]
    public void Group_and_exit_are_recognized()
    {
        Assert.Equal(new CommandLine(CommandKind.Group, "dev"), Parse("--group dev"));
        Assert.Equal(new CommandLine(CommandKind.Exit), Parse("--exit"));
    }

    [Fact]
    public void Settings_and_background_are_recognized()
    {
        Assert.Equal(new CommandLine(CommandKind.Settings), Parse("--settings"));
        Assert.Equal(new CommandLine(CommandKind.Settings, "dev"), Parse("--settings dev"));
        Assert.Equal(new CommandLine(CommandKind.Background), Parse("--background"));
        Assert.Contains("TaskbarPop.exe --settings [群組 id]", CommandLine.Usage);
        Assert.Contains("TaskbarPop.exe --background", CommandLine.Usage);
    }

    [Fact]
    public void Commands_of_the_installer_are_recognized_but_not_listed()
    {
        Assert.Equal(new CommandLine(CommandKind.AfterInstall), Parse("--after-install"));
        Assert.Equal(new CommandLine(CommandKind.DesktopShortcut), Parse("--desktop-shortcut"));
        Assert.Equal(new CommandLine(CommandKind.BeforeUninstall), Parse("--before-uninstall"));
        Assert.DoesNotContain("--after-install", CommandLine.Usage);
        Assert.DoesNotContain("--desktop-shortcut", CommandLine.Usage);
        Assert.DoesNotContain("--before-uninstall", CommandLine.Usage);
    }

    [Theory]
    [InlineData("--after-install dev")]
    [InlineData("--desktop-shortcut dev")]
    [InlineData("--before-uninstall dev")]
    [InlineData("--settings dev extra")]
    [InlineData("--background dev")]
    [InlineData("--group")]
    [InlineData("--group dev extra")]
    [InlineData("--install dev")]
    [InlineData("dev")]
    public void Anything_else_is_unknown(string text) =>
        Assert.Equal(CommandKind.Unknown, Parse(text).Kind);
}
