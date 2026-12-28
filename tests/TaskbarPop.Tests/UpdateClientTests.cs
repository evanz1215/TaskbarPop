using System.Collections.Concurrent;
using System.Net;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text;
using TaskbarPop.Update;

namespace TaskbarPop.Tests;

/// <summary>測試時才產生的金鑰。</summary>
internal sealed class UpdateKey : IDisposable
{
    private readonly ECDsa _key = ECDsa.Create(ECCurve.NamedCurves.nistP256);

    public string PublicKey => _key.ExportSubjectPublicKeyInfoPem();

    public UpdateManifest Sign(string version, byte[] installer) =>
        Sign(version, installer.Length, Convert.ToHexStringLower(SHA256.HashData(installer)));

    public UpdateManifest Sign(string version, long size, string sha256) => new(version, size, sha256,
        Convert.ToBase64String(_key.SignData(Encoding.UTF8.GetBytes($"TaskbarPop-update-v1\n{version}\n{size}\n{sha256}"), HashAlgorithmName.SHA256)));

    public static string Json(UpdateManifest m) =>
        $$"""{ "version": "{{m.Version}}", "size": {{m.Size}}, "sha256": "{{m.Sha256}}", "signature": "{{m.Signature}}" }""";

    public void Dispose() => _key.Dispose();
}

/// <summary>不連網路的 HTTP：記下要了哪些網址，回應由測試決定。</summary>
internal sealed class FakeWeb(Func<Uri, HttpResponseMessage> answer) : HttpMessageHandler
{
    public ConcurrentQueue<Uri> Requests { get; } = [];

    public static HttpResponseMessage Ok(byte[] content) => new(HttpStatusCode.OK) { Content = new ByteArrayContent(content) };

    public static HttpResponseMessage Ok(Stream content) => new(HttpStatusCode.OK) { Content = new StreamContent(content) };

    public static HttpResponseMessage Redirect(string location) =>
        new(HttpStatusCode.Found) { Headers = { Location = new Uri(location, UriKind.RelativeOrAbsolute) } };

    protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancel)
    {
        Requests.Enqueue(request.RequestUri!);
        return Task.FromResult(answer(request.RequestUri!));
    }
}

/// <summary>一次給一小段的內容；每一段之前先做 before，參數是已經給了幾個位元組。</summary>
internal sealed class SlowStream(byte[] content, int chunk, Func<int, CancellationToken, Task> before) : Stream
{
    private int _position;

    public override async ValueTask<int> ReadAsync(Memory<byte> buffer, CancellationToken cancel = default)
    {
        await before(_position, cancel);
        var count = Math.Min(Math.Min(chunk, buffer.Length), content.Length - _position);
        content.AsMemory(_position, count).CopyTo(buffer);
        _position += count;
        return count;
    }

    public override bool CanRead => true;
    public override bool CanSeek => false;
    public override bool CanWrite => false;
    public override long Length => throw new NotSupportedException();
    public override long Position { get => throw new NotSupportedException(); set => throw new NotSupportedException(); }
    public override void Flush() => throw new NotSupportedException();
    public override int Read(byte[] buffer, int offset, int count) => throw new NotSupportedException();
    public override long Seek(long offset, SeekOrigin origin) => throw new NotSupportedException();
    public override void SetLength(long value) => throw new NotSupportedException();
    public override void Write(byte[] buffer, int offset, int count) => throw new NotSupportedException();
}

public sealed class UpdateClientTests : IDisposable
{
    private const string ManifestAddress = "https://github.com/evanz1215/TaskbarPop/releases/latest/download/TaskbarPop-update.json";
    private const string InstallerAddress = "https://github.com/evanz1215/TaskbarPop/releases/download/v1.1.0/TaskbarPop-Setup-1.1.0.exe";

    private static readonly byte[] Installer = RandomNumberGenerator.GetBytes(1024 * 1024);

    private readonly UpdateKey _key = new();
    private readonly TempFolder _temp = new();

    public void Dispose()
    {
        _key.Dispose();
        _temp.Dispose();
    }

    private UpdateClient Client(FakeWeb web, bool allowHttp = false) =>
        new(UpdateAddresses.Official with { AllowHttp = allowHttp }, _key.PublicKey, () => web);

    private Task<UpdateManifest> GetManifest(string json) =>
        Client(new FakeWeb(_ => FakeWeb.Ok(Encoding.UTF8.GetBytes(json)))).GetManifestAsync(CancellationToken.None);

    [Fact]
    public async Task Signed_manifest_is_accepted()
    {
        var manifest = _key.Sign("1.1.0", Installer);
        var web = new FakeWeb(_ => FakeWeb.Ok(Encoding.UTF8.GetBytes(UpdateKey.Json(manifest))));

        Assert.Equal(manifest, await Client(web).GetManifestAsync(CancellationToken.None));
        Assert.Equal([new Uri(ManifestAddress)], web.Requests);
    }

    [Theory]
    [InlineData("version")]
    [InlineData("size")]
    [InlineData("sha256")]
    public async Task Changing_any_character_is_rejected(string field)
    {
        // 不管改哪一位，大小都還在範圍裡，所以擋下來的一定是簽章。
        var manifest = _key.Sign("1.1.0", 47_163_960, Convert.ToHexStringLower(SHA256.HashData(Installer)));
        var text = field switch { "version" => manifest.Version, "size" => $"{manifest.Size}", _ => manifest.Sha256 };
        for (var i = 0; i < text.Length; i++)
        {
            if (text[i] == '.')
                continue;
            var changed = text[..i] + (text[i] == '2' ? '3' : '2') + text[(i + 1)..];
            var json = UpdateKey.Json(field switch
            {
                "version" => manifest with { Version = changed },
                "size" => manifest with { Size = long.Parse(changed) },
                _ => manifest with { Sha256 = changed },
            });

            var problem = await Assert.ThrowsAsync<InvalidDataException>(() => GetManifest(json));
            Assert.Equal("The signature of the update manifest is not valid.", problem.Message);
        }
    }

    [Fact]
    public async Task Another_key_is_rejected()
    {
        using var other = new UpdateKey();

        var problem = await Assert.ThrowsAsync<InvalidDataException>(() => GetManifest(UpdateKey.Json(other.Sign("1.1.0", Installer))));

        Assert.Equal("The signature of the update manifest is not valid.", problem.Message);
    }

    [Theory]
    [InlineData("\"version\": \"1.1.0\", ", "")]
    [InlineData("\"size\": 1048576, ", "")]
    [InlineData("\"sha256\"", "\"sha\"")]
    [InlineData("\"signature\"", "\"sign\"")]
    [InlineData("\"1.1.0\"", "null")]
    [InlineData("1048576", "\"1048576\"")]
    [InlineData("{", "[")]
    [InlineData("{", "")]
    public async Task Missing_or_wrong_fields_are_rejected(string old, string replacement)
    {
        var json = UpdateKey.Json(_key.Sign("1.1.0", Installer));
        Assert.Contains(old, json);

        var problem = await Assert.ThrowsAsync<InvalidDataException>(() => GetManifest(json.Replace(old, replacement)));

        Assert.Equal("The update manifest is not valid.", problem.Message);
    }

    [Theory]
    [InlineData(1024 * 1024, true)]
    [InlineData(1024 * 1024 - 1, false)]
    [InlineData(300 * 1024 * 1024, true)]
    [InlineData(300 * 1024 * 1024 + 1, false)]
    public async Task Size_has_to_be_reasonable_even_when_signed(long size, bool accepted)
    {
        var manifest = _key.Sign("1.1.0", size, new string('a', 64));

        if (accepted)
            Assert.Equal(manifest, await GetManifest(UpdateKey.Json(manifest)));
        else
            await Assert.ThrowsAsync<InvalidDataException>(() => GetManifest(UpdateKey.Json(manifest)));
    }

    [Theory]
    [InlineData("1.1")]
    [InlineData("1.1.0\\\\..\\\\x")]
    public async Task Version_that_cannot_be_a_file_name_is_rejected_even_when_signed(string version)
    {
        var manifest = _key.Sign(version.Replace(@"\\", @"\"), Installer);

        var problem = await Assert.ThrowsAsync<InvalidDataException>(() => GetManifest(UpdateKey.Json(manifest with { Version = version })));

        Assert.Equal("The update manifest is not valid.", problem.Message);
    }

    [Fact]
    public async Task Manifest_can_have_64_KB_and_not_one_byte_more()
    {
        var manifest = _key.Sign("1.1.0", Installer);
        var full = UpdateKey.Json(manifest).PadRight(64 * 1024);

        Assert.Equal(manifest, await GetManifest(full));
        var problem = await Assert.ThrowsAsync<InvalidDataException>(() => GetManifest(full + " "));
        Assert.Equal("The update manifest is too large.", problem.Message);
    }

    [Fact]
    public async Task Installer_with_the_right_content_is_kept()
    {
        var web = new FakeWeb(address => address.Host == "github.com"
            ? FakeWeb.Redirect("https://release-assets.githubusercontent.com/a?b=c") : FakeWeb.Ok(Installer));
        var path = _temp.File(@"updates\TaskbarPop-Setup-1.1.0.exe");
        long last = 0;

        await Client(web).DownloadAsync(_key.Sign("1.1.0", Installer), path, total => last = total, CancellationToken.None);

        Assert.Equal(Installer, File.ReadAllBytes(path));
        Assert.Equal([path], Directory.GetFiles(_temp.File("updates")));
        Assert.Equal(Installer.Length, last);
        Assert.Equal([new Uri(InstallerAddress), new Uri("https://release-assets.githubusercontent.com/a?b=c")], web.Requests);
    }

    [Theory]
    [InlineData("one byte less", typeof(InvalidDataException))]
    [InlineData("one byte more", typeof(InvalidDataException))]
    [InlineData("another content", typeof(InvalidDataException))]
    [InlineData("interrupted", typeof(UpdateNetworkException))]
    [InlineData("not found", typeof(UpdateNetworkException))]
    [InlineData("cancelled", typeof(TaskCanceledException))]
    public async Task Anything_else_leaves_no_file(string what, Type expected)
    {
        using var cancel = new CancellationTokenSource();
        var web = new FakeWeb(_ => what switch
        {
            "one byte less" => FakeWeb.Ok(Installer[..^1]),
            "one byte more" => FakeWeb.Ok([.. Installer, 0]),
            "another content" => FakeWeb.Ok([.. Installer[..^1], (byte)~Installer[^1]]),
            "interrupted" => FakeWeb.Ok(new SlowStream(Installer, 100_000,
                (sent, _) => sent < 500_000 ? Task.CompletedTask : throw new IOException("connection lost"))),
            "cancelled" => FakeWeb.Ok(new SlowStream(Installer, 100_000, (sent, token) =>
            {
                if (sent < 500_000)
                    return Task.CompletedTask;
                cancel.Cancel();
                return Task.Delay(Timeout.Infinite, token);
            })),
            _ => new HttpResponseMessage(HttpStatusCode.NotFound),
        });
        Directory.CreateDirectory(_temp.File("updates"));
        var path = _temp.File(@"updates\TaskbarPop-Setup-1.1.0.exe");
        // 上一次留下的也不能被當成這一次的。
        File.WriteAllText(path, "舊的");

        var problem = await Record.ExceptionAsync(
            () => Client(web).DownloadAsync(_key.Sign("1.1.0", Installer), path, _ => { }, cancel.Token));

        Assert.Equal(expected, problem?.GetType());
        Assert.Empty(Directory.GetFileSystemEntries(_temp.File("updates")));
    }

    [Fact]
    public async Task Download_stops_as_soon_as_it_is_too_large()
    {
        var most = 0;
        var web = new FakeWeb(_ => FakeWeb.Ok(new SlowStream(new byte[Installer.Length * 4], 100_000, (sent, _) =>
        {
            most = sent;
            return Task.CompletedTask;
        })));

        var problem = await Assert.ThrowsAsync<InvalidDataException>(() => Client(web).DownloadAsync(
            _key.Sign("1.1.0", Installer), _temp.File("a.exe"), _ => { }, CancellationToken.None));

        Assert.Equal("The installer is larger than the manifest says.", problem.Message);
        Assert.Equal(1_000_000, most);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task Redirect_to_http_is_only_followed_by_the_test_build(bool allowHttp)
    {
        var web = new FakeWeb(address => address.Scheme == "https" ? FakeWeb.Redirect("http://example.test/a.exe") : FakeWeb.Ok(Installer));
        var path = _temp.File("a.exe");

        var problem = await Record.ExceptionAsync(
            () => Client(web, allowHttp).DownloadAsync(_key.Sign("1.1.0", Installer), path, _ => { }, CancellationToken.None));

        Assert.Equal(allowHttp ? null : "Refused to use http://example.test.", problem?.Message);
        Assert.Equal(allowHttp ? 2 : 1, web.Requests.Count);
        Assert.Equal(allowHttp, File.Exists(path));
    }

    [Fact]
    public async Task Endless_redirects_are_given_up()
    {
        var web = new FakeWeb(_ => FakeWeb.Redirect("/again"));

        await Assert.ThrowsAsync<UpdateNetworkException>(() => Client(web).GetManifestAsync(CancellationToken.None));

        Assert.Equal(6, web.Requests.Count);
    }

    [Fact]
    public void Real_connections_do_not_follow_redirects_on_their_own()
    {
        using var handler = Assert.IsType<SocketsHttpHandler>(UpdateClient.CreateHandler());

        Assert.False(handler.AllowAutoRedirect);
    }

    [Fact]
    public void Pages_for_the_user_are_on_the_release_page()
    {
        Assert.Equal("https://github.com/evanz1215/TaskbarPop/releases/latest", UpdateAddresses.Official.LatestPage.AbsoluteUri);
        Assert.Equal("https://github.com/evanz1215/TaskbarPop/releases/tag/v1.1.0", UpdateAddresses.Official.NotesPage("1.1.0").AbsoluteUri);
    }
}
