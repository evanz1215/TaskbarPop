namespace TaskbarPop.Update;

/// <summary>發布頁與檔案的網址。</summary>
/// <param name="Releases">發布頁的網址，結尾沒有斜線。</param>
/// <param name="AllowHttp">只有測試版可以用 http。</param>
internal sealed record UpdateAddresses(string Releases, bool AllowHttp = false)
{
    public static UpdateAddresses Official { get; } = new("https://github.com/evanz1215/TaskbarPop/releases");

    public Uri Manifest => new($"{Releases}/latest/download/TaskbarPop-update.json");

    /// <summary>手動下載用的頁面。</summary>
    public Uri LatestPage => new($"{Releases}/latest");

    public Uri Installer(string version) => new($"{Releases}/download/v{version}/{UpdateFiles.InstallerName(version)}");

    /// <summary>這一版的更新內容。</summary>
    public Uri NotesPage(string version) => new($"{Releases}/tag/v{version}");

    public bool Accepts(Uri address) => address.Scheme == Uri.UriSchemeHttps || (AllowHttp && address.Scheme == Uri.UriSchemeHttp);
}
