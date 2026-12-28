using System.Collections.Concurrent;
using System.IO.Pipes;
using TaskbarPop.Host;

namespace TaskbarPop.Tests;

public sealed class RequestPipeTests : IDisposable
{
    private static readonly DateTime Started = new(2026, 12, 25, 1, 2, 3, DateTimeKind.Utc);

    private readonly string _name = $"TaskbarPop-test-{Guid.NewGuid():N}";
    private readonly BlockingCollection<PopRequest> _received = [];
    private readonly CancellationTokenSource _stop = new();

    public void Dispose() => _stop.Cancel();

    private void Listen() => _ = Task.Run(() => RequestPipe.ListenAsync(_name, _received.Add, _stop.Token));

    private PopRequest? Next() => _received.TryTake(out var request, TimeSpan.FromSeconds(5)) ? request : null;

    [Fact]
    public void Requests_arrive_in_order_and_the_sender_learns_the_process_id()
    {
        Listen();

        Assert.Equal(Environment.ProcessId, RequestPipe.Send(_name, PopRequest.Open("ai-design", Started)));
        Assert.Equal(Environment.ProcessId, RequestPipe.Send(_name, PopRequest.Exit));

        Assert.Equal(new PopRequest("ai-design", Started), Next());
        Assert.Equal(PopRequest.Exit, Next());
    }

    [Fact]
    public void Sending_without_a_resident_reports_failure() =>
        Assert.Null(RequestPipe.Send(_name, PopRequest.Exit));

    [Fact]
    public async Task Silent_client_does_not_block_the_next_one()
    {
        Listen();
        using var silent = new NamedPipeClientStream(".", _name, PipeDirection.Out, PipeOptions.CurrentUserOnly);
        silent.Connect(5000);
        var sender = Task.Run(() =>
        {
            while (RequestPipe.Send(_name, PopRequest.Open("dev", Started)) is null) { }
        });

        var next = Next();

        Assert.Equal(new PopRequest("dev", Started), next);
        await sender.WaitAsync(TimeSpan.FromSeconds(5));
    }

    [Theory]
    [InlineData("")]
    [InlineData("hello")]
    [InlineData("update-now\t")]
    [InlineData("group\t12")]
    [InlineData("group\t12\t")]
    [InlineData("group\tx\tdev")]
    [InlineData("group\t9223372036854775807\tdev")]
    public void Unreadable_requests_are_ignored(string text) => Assert.Null(PopRequest.Decode(text));

    [Fact]
    public void Settings_requests_arrive_with_and_without_a_group()
    {
        Listen();

        Assert.Equal(Environment.ProcessId, RequestPipe.Send(_name, PopRequest.OpenSettings("dev")));
        Assert.Equal(Environment.ProcessId, RequestPipe.Send(_name, PopRequest.OpenSettings(null)));

        Assert.Equal(new PopRequest("dev", default, RequestKind.Settings), Next());
        Assert.Equal(new PopRequest(null, default, RequestKind.Settings), Next());
    }

    [Fact]
    public void Update_requests_arrive()
    {
        Listen();
        PopRequest[] requests = [PopRequest.CheckUpdate, PopRequest.UpdateNow, PopRequest.CancelUpdate];

        foreach (var request in requests)
            Assert.Equal(Environment.ProcessId, RequestPipe.Send(_name, request));

        Assert.Equal([RequestKind.CheckUpdate, RequestKind.UpdateNow, RequestKind.CancelUpdate], requests.Select(_ => Next()?.Kind));
    }

    // verify-update.ps1 直接送出這些文字。
    [Theory]
    [InlineData("check-update", RequestKind.CheckUpdate)]
    [InlineData("update-now", RequestKind.UpdateNow)]
    [InlineData("cancel-update", RequestKind.CancelUpdate)]
    [InlineData("exit", RequestKind.Exit)]
    public void Requests_without_details_are_a_single_word(string text, object kind) =>
        Assert.Equal(new PopRequest(null, default, (RequestKind)kind), PopRequest.Decode(text));

    [Fact]
    public void Group_id_survives_the_trip_even_with_a_tab()
    {
        var request = PopRequest.Open("群組\ta b", Started);
        Assert.Equal(request, PopRequest.Decode(request.Encode()));
    }
}
