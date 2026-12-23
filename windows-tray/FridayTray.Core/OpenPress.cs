namespace FridayTray.Core;

/// <summary>
/// The one talk-key recording that may be open (one microphone at a time). A new press ends it and waits,
/// for a bounded time and with no poll, until the earlier press has really finished (its stage released), so
/// the new press runs and is not dropped against the old one's lock. Once a recording's input is closed (it is
/// being worked out) it is no longer open: a new press does not end that.
/// </summary>
public sealed class OpenPress
{
    private readonly object _lock = new();
    private Entry? _current;

    /// <summary>One press's place here.</summary>
    public sealed class Entry
    {
        private readonly OpenPress _owner;
        internal readonly Action Cancel;
        internal readonly TaskCompletionSource Ended = new(TaskCreationOptions.RunContinuationsAsynchronously);
        internal bool Open = true;

        internal Entry(OpenPress owner, Action cancel)
        {
            _owner = owner;
            Cancel = cancel;
        }

        /// <summary>The recording's input is closed: it is being worked out, no longer cancelled by a new press.</summary>
        public void Closed()
        {
            lock (_owner._lock)
                Open = false;
        }

        /// <summary>The press has finished completely.</summary>
        public void End()
        {
            lock (_owner._lock)
            {
                Open = false;
                if (ReferenceEquals(_owner._current, this))
                    _owner._current = null;
            }
            Ended.TrySetResult();
        }
    }

    public bool IsOpen
    {
        get { lock (_lock) return _current is { Open: true }; }
    }

    /// <summary>A press begins; <paramref name="cancel"/> ends its recording with nothing asked.</summary>
    public Entry Begin(Action cancel)
    {
        var entry = new Entry(this, cancel);
        lock (_lock)
            _current = entry;
        return entry;
    }

    /// <summary>Ends the open press, if any (panic, a lock, the tray quitting). True if there was one.</summary>
    public bool Cancel()
    {
        Entry? e;
        lock (_lock)
            e = _current is { Open: true } c ? c : null;
        e?.Cancel();
        return e is not null;
    }

    /// <summary>Ends the open press and waits until it has finished, at most <paramref name="bound"/>. False if the bound ran out.</summary>
    public async Task<bool> CancelAndWaitAsync(TimeSpan bound, Func<TimeSpan, Task>? wait = null)
    {
        Entry? e;
        lock (_lock)
            e = _current is { Open: true } c ? c : null;
        if (e is null)
            return true;
        e.Cancel();
        return await Task.WhenAny(e.Ended.Task, (wait ?? Task.Delay)(bound)) == e.Ended.Task;
    }
}
