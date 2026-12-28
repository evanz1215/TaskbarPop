using System.ComponentModel;
using System.Diagnostics;
using TaskbarPop.Core;

namespace TaskbarPop.Shell;

internal enum LaunchOutcome { Started, CancelledByUser, Failed }

/// <param name="Message">失敗時要顯示給使用者的訊息，其他情況是 null。</param>
internal sealed record LaunchResult(LaunchOutcome Outcome, string? Message = null);

internal static class AppLauncher
{
    // 使用者在 UAC 視窗按了「否」。
    private const int CancelledByUser = 1223;

    /// <summary>不丟例外，結果都在回傳值裡。</summary>
    /// <param name="describe">失敗訊息的寫法，由目前的語言與原因產生；沒有時用項目的名稱。</param>
    public static LaunchResult Launch(PopItem item, Func<Texts, string, string>? describe = null)
    {
        try
        {
            using var process = Process.Start(StartInfoFor(item));
            return new LaunchResult(LaunchOutcome.Started);
        }
        catch (Exception ex)
        {
            return ResultFor(item, ex, describe);
        }
    }

    internal static LaunchResult ResultFor(PopItem item, Exception failure, Func<Texts, string, string>? describe = null)
    {
        if (failure is Win32Exception { NativeErrorCode: CancelledByUser })
            return new LaunchResult(LaunchOutcome.CancelledByUser);
        // Process.Start 的例外訊息前面有一段英文說明，改用錯誤碼取得 Windows 的原文。
        var reason = failure is Win32Exception win32 ? new Win32Exception(win32.NativeErrorCode).Message : failure.Message;
        var texts = Texts.Reload();
        return new LaunchResult(LaunchOutcome.Failed, describe is null ? texts.CannotOpen(item.Name, reason) : describe(texts, reason));
    }

    internal static ProcessStartInfo StartInfoFor(PopItem item)
    {
        var target = ShellTarget.For(item);
        // 沒指定時會沿用常駐程式的工作資料夾，有些程式會因此找不到自己的檔案。
        var folder = File.Exists(target) ? Path.GetDirectoryName(Path.GetFullPath(target)) : null;
        return new ProcessStartInfo(target)
        {
            UseShellExecute = true,
            // Windows 會依電腦的設定跳出確認。
            Verb = item.IsAdmin ? "runas" : "",
            WorkingDirectory = folder ?? Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),
        };
    }
}
