using System.Diagnostics;
using System.Security;

namespace TaskbarPop.Core;

/// <summary>讀寫使用者的設定檔。失敗時丟 IOException 或 UnauthorizedAccessException，原本的檔案不變。</summary>
internal static class SafeFile
{
    // 低 16 位元是 Windows 錯誤碼的 HRESULT。
    private const int Win32Error = unchecked((int)0x80070000);

    private static readonly TimeSpan RetryLimit = TimeSpan.FromSeconds(1);
    private static readonly TimeSpan RetryInterval = TimeSpan.FromMilliseconds(25);

    /// <summary>給使用者看的失敗原因：.NET 的訊息都是英文，常見的換成目前的語言，其他維持原訊息。</summary>
    public static string Reason(Exception ex) => ex switch
    {
        SecurityException => Texts.Current.FileInUse,
        _ when IsInUse(ex) => Texts.Current.FileInUse,
        IOException when (ex.HResult ^ Win32Error) is 39 or 112 => Texts.Current.DiskFull,
        _ => ex.Message,
    };

    // 拒絕存取、共用違規、鎖定違規、檔案被對應到記憶體。別的程式開著檔案時，取代它得到的是拒絕存取，和沒有權限分不出來。
    private static bool IsInUse(Exception ex) =>
        ex is UnauthorizedAccessException || (ex is IOException && (ex.HResult ^ Win32Error) is 5 or 32 or 33 or 1224);

    /// <summary>檔案不存在時回 null。</summary>
    public static byte[]? ReadOrNull(string path)
    {
        try
        {
            // 編輯器可能還開著檔案，所以允許別人同時寫入。
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            using var content = new MemoryStream();
            stream.CopyTo(content);
            return content.ToArray();
        }
        catch (Exception ex) when (ex is FileNotFoundException or DirectoryNotFoundException)
        {
            return null;
        }
    }

    /// <summary>做一次讀寫；檔案正被別的程式使用時稍後整個重做，超過約 1 秒才丟出最後一次的例外。其他錯誤立刻丟出。</summary>
    /// <param name="attempt">每次都要重讀檔案再決定寫什麼，才不會蓋掉等待期間別人寫的內容。</param>
    /// <param name="beforeRetry">每次重做之前呼叫，測試用。</param>
    public static T RetryWhileBusy<T>(Func<T> attempt, Action? beforeRetry = null)
    {
        // 從第一次失敗開始算，電腦再忙也至少會再試一次。
        var waited = new Stopwatch();
        while (true)
        {
            try { return attempt(); }
            catch (Exception ex) when (IsInUse(ex) && waited.Elapsed < RetryLimit) { waited.Start(); }
            Thread.Sleep(RetryInterval);
            beforeRetry?.Invoke();
        }
    }

    // 同一個執行緒再試時用同一個檔名：上次的暫存檔被別的程式開著而刪不掉時，這次會蓋掉它，不會越留越多。
    internal static string TempFor(string path) => $"{path}.{Environment.ProcessId}-{Environment.CurrentManagedThreadId}.tmp";

    /// <summary>先寫同資料夾的暫存檔再取代，寫到一半失敗也不會留下半個檔案。只試一次，要重試時由呼叫端用 RetryWhileBusy。</summary>
    public static void Write(string path, byte[] content, bool overwrite = true)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(path))!);
        var temp = TempFor(path);
        try
        {
            File.WriteAllBytes(temp, content);
            File.Move(temp, path, overwrite);
        }
        finally
        {
            try { File.Delete(temp); }
            // 刪不掉時一定還沒取代成功，要讓呼叫端看到原本的例外。
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        }
    }
}
