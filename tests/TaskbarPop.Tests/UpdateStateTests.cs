using TaskbarPop.Update;

namespace TaskbarPop.Tests;

public class UpdateStateTests
{
    private static readonly DateTimeOffset Noon = new(2026, 12, 27, 12, 0, 0, TimeSpan.Zero);

    // 格式正確就好，讀狀態檔時不看簽章。
    private static readonly UpdateManifest Manifest = new("1.1.0", 2_000_000, new string('a', 64), "AAAA");

    [Fact]
    public void Everything_that_is_written_is_read_back()
    {
        using var temp = new TempFolder();
        var path = temp.File(@"updates\state.json");
        var state = new UpdateState
        {
            Status = UpdateStatus.DownloadFailed, Manifest = Manifest, Percent = 12, LastChecked = Noon, LastFailedCheck = Noon.AddHours(1),
            DownloadFailures = 2, LastFailedDownload = Noon.AddHours(2), InstallAttempts = 1, WaitsForNextCheck = true, OpenSettings = true,
        };

        state.Write(path);

        Assert.Equal(state with { ProcessId = Environment.ProcessId }, UpdateState.TryRead(path));
        Assert.Equal([path], Directory.GetFiles(temp.File("updates")));
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("null")]
    [InlineData("[]")]
    [InlineData("{ \"status\": ")]
    [InlineData("{ \"status\": \"other\" }")]
    [InlineData("{ \"status\": 3 }")]
    [InlineData("{ \"status\": \"ready\", \"lastChecked\": \"2026-12-27T12:00:00+00:00\" }")]
    [InlineData("{ \"status\": \"upToDate\" }")]
    [InlineData("{ \"status\": \"none\", \"percent\": 101 }")]
    [InlineData("{ \"status\": \"none\", \"lastChecked\": \"昨天\" }")]
    [InlineData("{ \"status\": \"none\", \"manifest\": { \"version\": \"1.1.0\" } }")]
    [InlineData("{ \"status\": \"ready\", \"lastChecked\": \"2026-12-27T12:00:00+00:00\", \"manifest\": { \"version\": \"..\", \"size\": 2000000, \"sha256\": \"a\", \"signature\": \"AAAA\" } }")]
    public void Missing_or_broken_file_counts_as_none(string? content)
    {
        using var temp = new TempFolder();
        var path = temp.File("state.json");
        if (content is not null)
            File.WriteAllText(path, content);

        Assert.Equal(new UpdateState(), UpdateState.TryRead(path));
    }

    [Fact]
    public void Unreadable_file_is_not_mistaken_for_none()
    {
        using var temp = new TempFolder();
        var path = temp.File("state.json");
        new UpdateState { Status = UpdateStatus.CheckFailed }.Write(path);

        using (new HeldFile(path, FileShare.None))
            Assert.Null(UpdateState.TryRead(path));

        Assert.Equal(UpdateStatus.CheckFailed, UpdateState.TryRead(path)!.Status);
    }

    [Theory]
    [InlineData("Checking", false, false, "None")]
    [InlineData("Checking", false, true, "UpToDate")]
    [InlineData("Downloading", true, true, "Available")]
    [InlineData("Ready", true, true, "Ready")]
    [InlineData("CheckFailed", false, true, "CheckFailed")]
    public void Work_stops_when_the_program_that_wrote_it_is_gone(string status, bool hasManifest, bool hasChecked, string expected)
    {
        var state = new UpdateState
        {
            Status = Enum.Parse<UpdateStatus>(status), Manifest = hasManifest ? Manifest : null, LastChecked = hasChecked ? Noon : null, ProcessId = 1234,
        };

        Assert.Equal(expected, state.IfWriterIsGone(id => id != 1234).Status.ToString());
        Assert.Equal(state, state.IfWriterIsGone(id => id == 1234));
    }

    [Theory]
    [InlineData(true, false, "1.0.0", true, "Installing")]
    [InlineData(true, false, "1.1.0", false, "Installing")]
    [InlineData(false, true, "1.0.0", false, "Installing")]
    [InlineData(false, true, "1.0.0", true, "Installing")]
    [InlineData(false, true, "1.1.0", false, "Installing")]
    [InlineData(false, true, "1.1.0", true, "Installing")]
    [InlineData(false, false, "1.0.0", false, "InstallFailed")]
    [InlineData(false, false, "1.0.0", true, "InstallFailed")]
    [InlineData(false, false, "1.1.0", true, "InstallFailed")]
    [InlineData(false, false, "1.1.0", false, "UpToDate")]
    [InlineData(false, false, "1.2.0", false, "UpToDate")]
    public void Install_has_a_result_only_when_the_writer_and_setup_are_gone(
        bool writerRuns, bool setupRuns, string currentVersion, bool oldAppExists, string expected)
    {
        var state = new UpdateState
        {
            Status = UpdateStatus.Installing, Manifest = Manifest, LastChecked = Noon, InstallAttempts = 1, OpenSettings = true, ProcessId = 1234,
        };

        var shown = state.IfWriterIsGone(id => writerRuns && id == 1234, () => setupRuns, () => oldAppExists, currentVersion);

        Assert.Equal(expected switch
        {
            "Installing" => state,
            "InstallFailed" => state with { Status = UpdateStatus.InstallFailed, WaitsForNextCheck = true, OpenSettings = false },
            _ => new UpdateState { Status = UpdateStatus.UpToDate, LastChecked = Noon },
        }, shown);
    }

    [Fact]
    public void Running_program_is_recognized_by_its_id_and_name()
    {
        var state = new UpdateState { Status = UpdateStatus.Checking, ProcessId = Environment.ProcessId };

        Assert.Equal(UpdateStatus.Checking, state.IfWriterIsGone().Status);
        // 4 是 Windows 的 System，一定在執行，但是不是同一個程式。
        Assert.Equal(UpdateStatus.None, (state with { ProcessId = 4 }).IfWriterIsGone().Status);
        Assert.Equal(UpdateStatus.None, (state with { ProcessId = -1 }).IfWriterIsGone().Status);
    }
}
