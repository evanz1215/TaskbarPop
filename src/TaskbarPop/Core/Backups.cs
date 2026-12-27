using System.Globalization;
using System.Text.RegularExpressions;

namespace TaskbarPop.Core;

/// <summary>把設定檔的原始位元組存到同一層的 backups 資料夾。失敗時丟 IOException 或 UnauthorizedAccessException。</summary>
internal static class Backups
{
    /// <summary>第一次改動前的樣子，已經有的永不覆寫。</summary>
    public static void SaveOriginal(string file, byte[] content)
    {
        var path = Path.Combine(FolderFor(file), $"{Path.GetFileNameWithoutExtension(file)}-original.json");
        if (!File.Exists(path))
            SafeFile.Write(path, content, overwrite: false);
    }

    /// <param name="keep">連同這一份最多留幾份；null 表示不刪舊的。</param>
    public static void SaveDated(string file, byte[] content, DateTime now, int? keep = null)
    {
        var folder = FolderFor(file);
        var name = Path.GetFileNameWithoutExtension(file);
        var stamp = now.ToString("yyyyMMdd-HHmmss", CultureInfo.InvariantCulture);
        var older = Dated(folder, name);
        // 接著最大的號碼往下編，不補前面的空號：補了會被當成最舊的刪掉。
        var number = older.Where(b => b.Stamp == stamp).Select(b => b.Number).DefaultIfEmpty(0).Max() + 1;
        SafeFile.Write(
            Path.Combine(folder, number == 1 ? $"{name}-{stamp}.json" : $"{name}-{stamp}-{number}.json"),
            content, overwrite: false);

        if (keep is not { } count)
            return;
        foreach (var backup in older.OrderByDescending(b => b.Stamp, StringComparer.Ordinal).ThenByDescending(b => b.Number).Skip(count - 1))
        {
            try { File.Delete(backup.Path); }
            // 新的備份已經存好了，舊的刪不掉不影響存檔。
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        }
    }

    private static string FolderFor(string file) => Path.Combine(Path.GetDirectoryName(Path.GetFullPath(file))!, "backups");

    private static List<(string Path, string Stamp, int Number)> Dated(string folder, string name)
    {
        if (!Directory.Exists(folder))
            return [];
        var pattern = new Regex($@"^{Regex.Escape(name)}-([0-9]{{8}}-[0-9]{{6}})(?:-([0-9]{{1,6}}))?\.json\z");
        return [.. Directory.GetFiles(folder)
            .Select(path => (Path: path, Match: pattern.Match(Path.GetFileName(path))))
            .Where(f => f.Match.Success)
            .Select(f => (f.Path, f.Match.Groups[1].Value,
                f.Match.Groups[2].Success ? int.Parse(f.Match.Groups[2].Value, CultureInfo.InvariantCulture) : 1))];
    }
}
