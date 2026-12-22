namespace FridayTray.Core;

/// <summary>Where a new ask has got to while an earlier one is still being answered.</summary>
public enum AskStep { BoxOpened, BoxCancelled, LocalAnswered, HotkeyPressed, PetPressed, WakeHeard, ModelAsk }

/// <summary>
/// "The newest question wins" applies only once a new question is really sent to the model. Opening the
/// ask box, pressing Esc, a local answer (the time, a sum) and the keys (Win+Y, the pet, the wake word,
/// which only stop speech and listening) leave the running ask and its answer window alone.
/// </summary>
public static class InflightPolicy
{
    public static bool CancelRunning(bool askRunning, AskStep step) => askRunning && step == AskStep.ModelAsk;
}

/// <summary>
/// The one owner of the ask being answered by the model, and of "an ask box is open". <see cref="Begin"/>
/// starts a model ask: the previous one is cancelled at once and this one is the current one (the newest
/// wins, nothing is dropped, nothing waits). Only a token can end its own ask: disposing an old token
/// never touches a newer one, so a late finish or a throw cannot wipe what a later ask set up.
/// </summary>
public sealed class AskRun
{
    private readonly object _lock = new();
    private Token? _current;
    private bool _stage;

    public bool Running { get { lock (_lock) return _current is not null; } }
    public bool StageOpen { get { lock (_lock) return _stage; } }
    public bool Busy { get { lock (_lock) return _current is not null || _stage; } }

    public Token Begin()
    {
        Token? old;
        var token = new Token(this);
        lock (_lock)
        {
            old = _current;
            _current = token;
        }
        old?.CancelQuietly();
        return token;
    }

    /// <summary>The current ask is stopped (a stop or cancel control); no later one is touched.</summary>
    public bool CancelCurrent()
    {
        Token? current;
        lock (_lock)
            current = _current;
        current?.CancelQuietly();
        return current is not null;
    }

    /// <summary>A step that is not a model question; cancels the running ask only if <see cref="InflightPolicy"/> says so.</summary>
    public void OnStep(AskStep step)
    {
        if (InflightPolicy.CancelRunning(Running, step))
            CancelCurrent();
    }

    /// <summary>One ask box (or listening) at a time: null when one is open. Dispose it when the box is over.</summary>
    public IDisposable? TryEnterStage()
    {
        lock (_lock)
        {
            if (_stage)
                return null;
            _stage = true;
            return new Stage(this);
        }
    }

    private sealed class Stage(AskRun owner) : IDisposable
    {
        private int _done;

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _done, 1) == 0)
                lock (owner._lock)
                    owner._stage = false;
        }
    }

    public sealed class Token : IDisposable
    {
        private readonly AskRun _owner;
        private readonly CancellationTokenSource _cts = new();
        private readonly CancellationToken _token;
        private int _disposed;

        internal Token(AskRun owner)
        {
            _owner = owner;
            _token = _cts.Token;
        }

        public CancellationToken Cancel => _token;
        public bool IsCancelled => _token.IsCancellationRequested;
        public bool IsCurrent { get { lock (_owner._lock) return _owner._current == this; } }

        internal void CancelQuietly()
        {
            try { _cts.Cancel(); }
            catch (ObjectDisposedException) { }
        }

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _disposed, 1) != 0)
                return;
            lock (_owner._lock)
            {
                if (_owner._current == this)
                    _owner._current = null;
            }
            _cts.Dispose();
        }
    }
}
