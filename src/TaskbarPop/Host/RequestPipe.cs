using System.IO.Pipes;
using System.Text;

namespace TaskbarPop.Host;

/// <summary>用戶端把要求寫進具名管道後就關閉，常駐程式讀到結尾為止。只有同一個使用者能連。</summary>
internal static class RequestPipe
{
    private const int ConnectMs = 500;
    private const int MaxBytes = 4096;
    private static readonly TimeSpan ReadTimeout = TimeSpan.FromSeconds(1);
    private static readonly TimeSpan RetryDelay = TimeSpan.FromSeconds(1);

    /// <summary>送出要求，回傳常駐程式的程序 id；連不上時回 null。</summary>
    public static int? Send(string pipeName, PopRequest request)
    {
        using var pipe = new NamedPipeClientStream(".", pipeName, PipeDirection.Out, PipeOptions.CurrentUserOnly);
        try
        {
            pipe.Connect(ConnectMs);
            var server = HostNative.ServerProcessId(pipe.SafePipeHandle);
            // 使用者點的是這個程序，要由它把「可以拿到焦點」的資格讓給常駐程式。
            HostNative.AllowSetForegroundWindow(server);
            pipe.Write(Encoding.UTF8.GetBytes(request.Encode()));
            return server;
        }
        catch (Exception ex) when (ex is TimeoutException or IOException)
        {
            return null;
        }
    }

    /// <summary>一直接收要求，直到 stop 被取消。received 會在背景執行緒上呼叫。</summary>
    public static async Task ListenAsync(string pipeName, Action<PopRequest> received, CancellationToken stop = default)
    {
        while (!stop.IsCancellationRequested)
        {
            try
            {
                await using var pipe = new NamedPipeServerStream(pipeName, PipeDirection.In, 1,
                    PipeTransmissionMode.Byte, PipeOptions.CurrentUserOnly | PipeOptions.Asynchronous);
                while (true)
                {
                    await pipe.WaitForConnectionAsync(stop).ConfigureAwait(false);
                    var request = await ReadAsync(pipe, stop).ConfigureAwait(false);
                    pipe.Disconnect();
                    if (request is not null)
                        received(request);
                }
            }
            catch (OperationCanceledException) when (stop.IsCancellationRequested)
            {
            }
            catch (Exception ex)
            {
                ErrorLog.Write(ex);
                await Task.Delay(RetryDelay, stop).ConfigureAwait(ConfigureAwaitOptions.SuppressThrowing);
            }
        }
    }

    private static async Task<PopRequest?> ReadAsync(NamedPipeServerStream pipe, CancellationToken stop)
    {
        // 連上卻不送資料的用戶端不能擋住後面的人。
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(stop);
        timeout.CancelAfter(ReadTimeout);
        var buffer = new byte[MaxBytes];
        var length = 0;
        try
        {
            while (length < buffer.Length)
            {
                var read = await pipe.ReadAsync(buffer.AsMemory(length), timeout.Token).ConfigureAwait(false);
                if (read == 0)
                    return PopRequest.Decode(Encoding.UTF8.GetString(buffer, 0, length));
                length += read;
            }
        }
        catch (OperationCanceledException) when (!stop.IsCancellationRequested)
        {
        }
        catch (IOException)
        {
        }
        return null;
    }
}
