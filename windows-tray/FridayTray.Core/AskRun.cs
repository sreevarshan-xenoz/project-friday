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
/// A replaced ask's daemon goal is cancelled by its request id through <paramref name="cancelGoal"/>
/// (see <see cref="AskGoal"/>); it never waits for that.
/// </summary>
public sealed class AskRun(Action<string>? cancelGoal = null)
{
    private readonly object _lock = new();
    private Token? _current;
    // Replaced asks whose friday-ctl may still be waiting a moment for its goal's id.
    private readonly HashSet<Token> _replaced = [];
    private bool _stage;

    public bool Running { get { lock (_lock) return _current is not null; } }
    public bool StageOpen { get { lock (_lock) return _stage; } }
    public bool Busy { get { lock (_lock) return _current is not null || _stage; } }

    public Token Begin()
    {
        Token? old;
        var token = new Token(this, new AskGoal(cancelGoal));
        lock (_lock)
        {
            old = _current;
            _current = token;
            if (old is not null)
                _replaced.Add(old);
        }
        old?.Replace();
        return token;
    }

    /// <summary>
    /// The current ask is stopped (a stop or cancel control, the tray exiting); no later one is touched.
    /// Its friday-ctl stops; the daemon's goal is not named (the tray's exit takes the daemon with it).
    /// </summary>
    public bool CancelCurrent()
    {
        Token? current;
        lock (_lock)
            current = _current;
        current?.Stop();
        return current is not null;
    }

    /// <summary>
    /// The tray is exiting: the current ask and every replaced one still waiting for its goal's id stop their
    /// friday-ctl, and no goal is named after this (the daemon goes with the tray).
    /// </summary>
    public void StopAll()
    {
        Token[] all;
        lock (_lock)
            all = _current is null ? [.. _replaced] : [.. _replaced, _current];
        foreach (var token in all)
            token.Stop();
    }

    /// <summary>Panic: replaced asks still waiting for an id stop, and none starts a cancel any more. The current ask is left to end with the daemon.</summary>
    public void StopReplaced()
    {
        Token[] replaced;
        lock (_lock)
            replaced = [.. _replaced];
        foreach (var token in replaced)
            token.Stop();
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

        internal Token(AskRun owner, AskGoal goal)
        {
            _owner = owner;
            Goal = goal;
            _token = _cts.Token;
        }

        /// <summary>The daemon's goal behind this ask: read its id from friday-ctl's output, cancel it when replaced.</summary>
        public AskGoal Goal { get; }

        public CancellationToken Cancel => _token;
        public bool IsCancelled => _token.IsCancellationRequested;
        public bool IsCurrent { get { lock (_owner._lock) return _owner._current == this; } }

        internal void Replace()
        {
            CancelQuietly();
            Goal.Replaced();
        }

        internal void Stop()
        {
            CancelQuietly();
            Goal.Stopped();
        }

        private void CancelQuietly()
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
                _owner._replaced.Remove(this);
            }
            _cts.Dispose();
            Goal.Dispose();
        }
    }
}
