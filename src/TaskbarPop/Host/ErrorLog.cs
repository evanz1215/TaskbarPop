using TaskbarPop.Core;

namespace TaskbarPop.Host;

internal static class ErrorLog
{
    /// <summary>不丟例外：寫不進記錄檔時，沒有更好的地方可以說了。</summary>
    public static void Write(Exception error)
    {
        try
        {
            Directory.CreateDirectory(AppPaths.Home);
            File.AppendAllText(AppPaths.ErrorLogFile, $"{DateTime.Now:yyyy-MM-dd HH:mm:ss} {error}\n\n");
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
        }
    }

    /// <summary>寫進記錄檔並告訴使用者，訊息關閉後才會回來。</summary>
    public static void WriteAndShow(Exception error)
    {
        Write(error);
        MessageDialog.Show(Texts.Reload().Problem(error.Message, AppPaths.ErrorLogFile));
    }
}
