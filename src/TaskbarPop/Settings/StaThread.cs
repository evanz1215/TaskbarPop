using System.Collections.Concurrent;

namespace TaskbarPop.Settings;

/// <summary>照順序執行工作的背景執行緒。Shell 的元件要在 STA 使用，不能放進執行緒集區。</summary>
internal sealed class StaThread
{
    private readonly BlockingCollection<Action> _work = [];

    public StaThread(string name)
    {
        var thread = new Thread(() =>
        {
            foreach (var action in _work.GetConsumingEnumerable())
                action();
        })
        { IsBackground = true, Name = name };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
    }

    public Task<T> Run<T>(Func<T> work)
    {
        var done = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
        _work.Add(() =>
        {
            try { done.SetResult(work()); }
            catch (Exception ex) { done.SetException(ex); }
        });
        return done.Task;
    }
}
