using TaskbarPop.Shell;

namespace TaskbarPop.Tests;

/// <summary>記下請求但不碰真的工作列；Answers 由測試決定什麼時候回來。</summary>
internal sealed class FakePin : ITaskbarPin
{
    public bool IsSupported { get; set; } = true;

    public bool IsAllowed { get; set; } = true;

    /// <summary>請求時直接丟出。</summary>
    public Exception? Failure { get; set; }

    /// <summary>程序依序換過的 AppUserModelID。</summary>
    public List<string> AppIds { get; } = [];

    /// <summary>每個請求發出時程序的 AppUserModelID。</summary>
    public List<string> Requested { get; } = [];

    public List<TaskCompletionSource<bool>> Answers { get; } = [];

    public bool CanUnpin { get; set; }

    /// <summary>依序取消釘選的 AppUserModelID。</summary>
    public List<string> Unpinned { get; } = [];

    /// <summary>取消釘選的結果；丟例外的測試換成失敗的 Task。</summary>
    public Task<bool> UnpinAnswer { get; set; } = Task.FromResult(true);

    public Task<bool> UnpinAsync(string appId)
    {
        Unpinned.Add(appId);
        return UnpinAnswer;
    }

    public void UseAppId(string appId) => AppIds.Add(appId);

    public Task<bool> RequestAsync()
    {
        Requested.Add(AppIds[^1]);
        if (Failure is not null)
            throw Failure;
        Answers.Add(new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously));
        return Answers[^1].Task;
    }
}
