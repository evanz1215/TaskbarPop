namespace TaskbarPop.Tests;

/// <summary>像別的程式一樣開著檔案；預設什麼都允許，但是檔案仍然不能被取代。</summary>
internal sealed class HeldFile(string path, FileShare share = FileShare.ReadWrite | FileShare.Delete) : IDisposable
{
    private readonly FileStream _stream = new(path, FileMode.Open, FileAccess.Read, share);
    private Thread? _release;

    /// <summary>由另一個執行緒在這段時間後放開。</summary>
    public void ReleaseAfter(TimeSpan time)
    {
        _release = new Thread(() =>
        {
            Thread.Sleep(time);
            _stream.Dispose();
        });
        _release.Start();
    }

    /// <summary>等到真的放開才回來。</summary>
    public void Dispose()
    {
        _release?.Join();
        _stream.Dispose();
    }
}
