using System.Net.Http;
using System.Security.Cryptography;
using TaskbarPop.Core;

namespace TaskbarPop.Update;

/// <summary>連不上、逾時、傳到一半中斷，或伺服器沒有給檔案。</summary>
internal sealed class UpdateNetworkException(string message, Exception? inner = null) : Exception(message, inner);

/// <summary>
/// 從網路取得小檔與安裝檔。網路問題丟 UpdateNetworkException，內容不能相信時丟 InvalidDataException，
/// 其他例外是這台電腦的問題，例如磁碟滿了。
/// </summary>
/// <param name="createHandler">第一次連線時才呼叫，沒有要連線就不載入網路元件。它不能自己跟著轉址，每一次轉到哪裡都要在這裡檢查。</param>
internal sealed class UpdateClient(UpdateAddresses addresses, string publicKey, Func<HttpMessageHandler>? createHandler = null)
{
    private const int MaxRedirects = 5;

    // 只限制多久沒有動靜，不限制總共多久：網路慢時安裝檔要下載很久。
    private static readonly TimeSpan SilenceLimit = TimeSpan.FromSeconds(60);

    private readonly Lazy<HttpClient> _http = new(() => new HttpClient((createHandler ?? CreateHandler)())
    {
        Timeout = Timeout.InfiniteTimeSpan,
        DefaultRequestHeaders = { { "User-Agent", "TaskbarPop" } },
    });

    /// <summary>取得小檔，回傳的一定通過簽章檢查。</summary>
    public async Task<UpdateManifest> GetManifestAsync(CancellationToken cancel)
    {
        var content = new byte[UpdateManifest.MaxBytes + 1];
        var length = 0;
        await ReceiveAsync(addresses.Manifest, content, received =>
        {
            length += received.Length;
            if (length > UpdateManifest.MaxBytes)
                throw new InvalidDataException("The update manifest is too large.");
            return ValueTask.FromResult(content.AsMemory(length));
        }, cancel).ConfigureAwait(false);
        return UpdateManifest.Read(content.AsSpan(0, length), publicKey);
    }

    /// <summary>下載安裝檔。內容完全正確才會有這個檔案，否則連下載到一半的也不留。</summary>
    /// <param name="progress">每收到一段就呼叫，參數是目前總共幾個位元組。</param>
    public async Task DownloadAsync(UpdateManifest manifest, string path, Action<long> progress, CancellationToken cancel)
    {
        var part = path + UpdateFiles.PartExtension;
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            File.Delete(path);
            using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
            long total = 0;
            var file = new FileStream(part, FileMode.Create, FileAccess.Write, FileShare.None);
            await using (file.ConfigureAwait(false))
            {
                var buffer = new byte[128 * 1024];
                await ReceiveAsync(addresses.Installer(manifest.Version), buffer, async received =>
                {
                    total += received.Length;
                    if (total > manifest.Size)
                        throw new InvalidDataException("The installer is larger than the manifest says.");
                    hash.AppendData(received.Span);
                    await file.WriteAsync(received, cancel).ConfigureAwait(false);
                    progress(total);
                    return buffer;
                }, cancel).ConfigureAwait(false);
            }
            if (total != manifest.Size || !manifest.Matches(hash.GetHashAndReset()))
                throw new InvalidDataException("The installer does not match the manifest.");
            cancel.ThrowIfCancellationRequested();
            // 防毒軟體常會打開剛寫好的檔案。
            SafeFile.RetryWhileBusy(() =>
            {
                File.Move(part, path, overwrite: true);
                return true;
            });
        }
        catch
        {
            UpdateFiles.TryDelete(part);
            throw;
        }
    }

    /// <summary>把內容一段一段交給 received，它回傳下一段要放在哪裡。</summary>
    private async Task ReceiveAsync(
        Uri address, Memory<byte> buffer, Func<ReadOnlyMemory<byte>, ValueTask<Memory<byte>>> received, CancellationToken cancel)
    {
        using var silence = CancellationTokenSource.CreateLinkedTokenSource(cancel);
        using var response = await SendAsync(address, silence, cancel).ConfigureAwait(false);
        var body = await NetworkAsync(() => response.Content.ReadAsStreamAsync(silence.Token), cancel).ConfigureAwait(false);
        await using (body.ConfigureAwait(false))
        {
            while (true)
            {
                silence.CancelAfter(SilenceLimit);
                var read = await NetworkAsync(() => body.ReadAsync(buffer, silence.Token).AsTask(), cancel).ConfigureAwait(false);
                if (read == 0)
                    return;
                buffer = await received(buffer[..read]).ConfigureAwait(false);
            }
        }
    }

    private async Task<HttpResponseMessage> SendAsync(Uri address, CancellationTokenSource silence, CancellationToken cancel)
    {
        for (var redirects = 0; redirects <= MaxRedirects; redirects++)
        {
            if (!addresses.Accepts(address))
                throw new InvalidDataException($"Refused to use {address.Scheme}://{address.Host}.");
            silence.CancelAfter(SilenceLimit);
            using var request = new HttpRequestMessage(HttpMethod.Get, address);
            var response = await NetworkAsync(
                () => _http.Value.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, silence.Token), cancel).ConfigureAwait(false);
            if (response.IsSuccessStatusCode)
                return response;
            var (status, location) = ((int)response.StatusCode, response.Headers.Location);
            response.Dispose();
            if (status is not (301 or 302 or 303 or 307 or 308) || location is null)
                throw new UpdateNetworkException($"The server returned {status}.");
            address = new Uri(address, location);
        }
        throw new UpdateNetworkException("Too many redirects.");
    }

    /// <summary>只包住網路的動作，才分得出是網路還是磁碟的問題。</summary>
    private static async Task<T> NetworkAsync<T>(Func<Task<T>> action, CancellationToken cancel)
    {
        try
        {
            return await action().ConfigureAwait(false);
        }
        catch (Exception ex) when (ex is HttpRequestException or IOException)
        {
            throw new UpdateNetworkException(ex.Message, ex);
        }
        catch (OperationCanceledException ex) when (!cancel.IsCancellationRequested)
        {
            throw new UpdateNetworkException("The server stopped responding.", ex);
        }
    }

    internal static HttpMessageHandler CreateHandler() => new SocketsHttpHandler { AllowAutoRedirect = false };
}
