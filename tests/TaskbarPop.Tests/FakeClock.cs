namespace TaskbarPop.Tests;

/// <summary>時間只在呼叫 Advance 時前進，計時器也跟著它。計時器只能響一次：設定視窗不定時輪詢。</summary>
internal sealed class FakeClock : TimeProvider
{
    private readonly List<Timer> _timers = [];
    private long _now;

    public override long TimestampFrequency => TimeSpan.TicksPerSecond;

    public override long GetTimestamp() => _now;

    public override ITimer CreateTimer(TimerCallback callback, object? state, TimeSpan dueTime, TimeSpan period)
    {
        var timer = new Timer(this, () => callback(state));
        timer.Change(dueTime, period);
        return timer;
    }

    /// <summary>每 100ms 一步，中間處理完訊息，等待的人才會照順序接著做。</summary>
    public void Advance(TimeSpan time)
    {
        for (var end = _now + time.Ticks; _now < end;)
        {
            Ui.Settle();
            _now = Math.Min(end, _now + TimeSpan.FromMilliseconds(100).Ticks);
            foreach (var timer in _timers.Where(t => t.Due <= _now).ToList())
            {
                _timers.Remove(timer);
                timer.Fire();
            }
            Ui.Settle();
        }
    }

    private sealed class Timer(FakeClock clock, Action fire) : ITimer
    {
        public long Due { get; private set; }

        public void Fire() => fire();

        public bool Change(TimeSpan dueTime, TimeSpan period)
        {
            if (period != Timeout.InfiniteTimeSpan)
                throw new NotSupportedException("計時器不能重複響");
            clock._timers.Remove(this);
            if (dueTime != Timeout.InfiniteTimeSpan)
            {
                Due = clock._now + dueTime.Ticks;
                clock._timers.Add(this);
            }
            return true;
        }

        public void Dispose() => clock._timers.Remove(this);

        public ValueTask DisposeAsync()
        {
            Dispose();
            return ValueTask.CompletedTask;
        }
    }
}
