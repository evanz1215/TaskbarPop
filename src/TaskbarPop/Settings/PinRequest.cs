using TaskbarPop.Host;
using TaskbarPop.Shell;

namespace TaskbarPop.Settings;

internal enum PinAnswer
{
    Pinned,
    /// <summary>Windows 回 false、出錯，或一直不允許而沒有發出請求。</summary>
    NotPinned,
    /// <summary>已經發出，但是使用者太久沒有回應；之後仍然可能回來。</summary>
    NoAnswer,
}

/// <summary>請 Windows 釘選一個群組，並等使用者確認。捷徑要先放進開始功能表。要在 UI 執行緒使用。</summary>
/// <param name="isInForeground">設定視窗是不是在前景，不在時 Windows 不允許請求。</param>
internal sealed class PinRequest(ITaskbarPin taskbar, Func<bool> isInForeground, TimeProvider clock)
{
    // 捷徑剛放進開始功能表時還不允許，要等 Windows 讀到它。
    private static readonly TimeSpan AllowTimeout = TimeSpan.FromSeconds(15);
    private static readonly TimeSpan AllowInterval = TimeSpan.FromMilliseconds(100);
    private static readonly TimeSpan AnswerTimeout = TimeSpan.FromSeconds(60);
    // 不用等使用者確認。
    private static readonly TimeSpan UnpinTimeout = TimeSpan.FromSeconds(10);

    public bool IsSupported => taskbar.IsSupported;

    public bool IsDirect => taskbar.IsDirect;

    /// <summary>不丟例外。沒有成功、出錯或太久沒有回應時是 false。</summary>
    public async Task<bool> UnpinAsync(string groupId)
    {
        try
        {
            return await taskbar.UnpinAsync(ShortcutWriter.AppUserModelIdFor(groupId)).WaitAsync(UnpinTimeout, clock);
        }
        // COM 的 HRESULT 會被轉成各種例外型別。
        catch (Exception ex)
        {
            ErrorLog.Write(ex);
            return false;
        }
    }

    /// <summary>不丟例外。回來時，程序的 AppUserModelID 已經換回設定視窗的。</summary>
    /// <param name="exists">群組還在不在；不在時不發出請求，等待期間復原了就繼續。</param>
    /// <returns>Late 只有 NoAnswer 時才有值，是還沒回來的那個請求。</returns>
    public async Task<(PinAnswer Answer, Task<bool>? Late)> AskAsync(string groupId, Func<bool> exists)
    {
        try
        {
            taskbar.UseAppId(ShortcutWriter.AppUserModelIdFor(groupId));
            try
            {
                var started = clock.GetTimestamp();
                while (!(exists() && isInForeground() && taskbar.IsAllowed))
                {
                    if (clock.GetElapsedTime(started) >= AllowTimeout)
                        return (PinAnswer.NotPinned, null);
                    await Task.Delay(AllowInterval, clock);
                }

                var request = taskbar.RequestAsync();
                using var answered = new CancellationTokenSource();
                await Task.WhenAny(request, Task.Delay(AnswerTimeout, clock, answered.Token));
                answered.Cancel();
                if (!request.IsCompleted)
                    return (PinAnswer.NoAnswer, request);
                return (await request ? PinAnswer.Pinned : PinAnswer.NotPinned, null);
            }
            finally
            {
                taskbar.UseAppId(ShortcutWriter.SettingsAppUserModelId);
            }
        }
        // COM 的 HRESULT 會被轉成各種例外型別。
        catch (Exception ex)
        {
            ErrorLog.Write(ex);
            return (PinAnswer.NotPinned, null);
        }
    }
}
