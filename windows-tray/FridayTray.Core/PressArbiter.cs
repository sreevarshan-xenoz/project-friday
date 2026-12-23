namespace FridayTray.Core;

/// <summary>What a press became.</summary>
public enum PressOutcome
{
    /// <summary>Let go (or not seen held) before the delay was over: the ask box opens.</summary>
    Tap,
    /// <summary>Still held at a look at or after the delay: it listens.</summary>
    Hold,
    /// <summary>Ended by something other than the person's key (a lock, a secure desktop, sleep, a new press): nothing is asked, nothing is opened.</summary>
    Discard,
}

/// <summary>
/// Watches one press, on a thread of its own, and says what it was (<see cref="PressDecision"/>). It looks
/// at the ask key only (is it down?) every <see cref="Every"/>, from the press until the delay is over, then
/// ends: the one bounded poll of a press (the key has no event to wait for without a keyboard hook, which FRIDAY
/// does not install for this). Every outside thing is handed in so a test can fake it: the key's state, the
/// tick clock, whether the user's own desktop is the one in front, and how to pause.
/// A key not down is a tap, a key down at a look at or after the delay is a hold. A key not down is never a
/// hold: so a hold is lost, and becomes a tap (nothing is transcribed, the ask box
/// opens), only if this thread got no turn from before the delay until after the key was let go. On the lock
/// screen or a secure desktop (a UAC prompt) the keys are not seen at all: that is a discard, as is a lock,
/// sleep or a new press (<see cref="Interrupt"/>).
/// </summary>
public sealed class PressArbiter
{
    /// <summary>The time between looks.</summary>
    public static readonly TimeSpan Every = TimeSpan.FromMilliseconds(10);

    private readonly uint _pressMs;
    private readonly TimeSpan _delay;
    private readonly Func<bool> _held;
    private readonly Func<uint> _nowMs;
    private readonly Func<bool> _desktopIsUsers;
    private readonly ManualResetEventSlim _stop = new();
    private volatile bool _interrupted;

    public PressArbiter(uint pressMs, TimeSpan delay, Func<bool> held, Func<uint> nowMs, Func<bool> desktopIsUsers)
    {
        _pressMs = pressMs;
        _delay = delay;
        _held = held;
        _nowMs = nowMs;
        _desktopIsUsers = desktopIsUsers;
    }

    /// <summary>The session was locked or disconnected, the machine is going to sleep, or a new press ended this one. Wakes the watch.</summary>
    public void Interrupt()
    {
        _interrupted = true;
        try { _stop.Set(); } catch (ObjectDisposedException) { }
    }

    public bool Interrupted => _interrupted;

    /// <summary>One look: the outcome, or null if it is not decided yet.</summary>
    public PressOutcome? Look()
    {
        if (_interrupted)
            return PressOutcome.Discard;
        var verdict = PressDecision.Look(_pressMs, _nowMs(), _delay, _held());
        if (verdict == PressVerdict.Open)
            return null;
        // Nothing is seen on a desktop that is not the person's own, held or not.
        if (!_desktopIsUsers())
            return PressOutcome.Discard;
        return verdict == PressVerdict.Hold ? PressOutcome.Hold : PressOutcome.Tap;
    }

    /// <summary>
    /// Looks every <see cref="Every"/> until the press is decided (at the latest at the first look at or after the
    /// delay). Blocks: run it on a thread of its own. <paramref name="pause"/> waits for the time given and says
    /// false when interrupted (default: waits on <see cref="Interrupt"/>).
    /// </summary>
    public PressOutcome Watch(Func<TimeSpan, bool>? pause = null)
    {
        pause ??= t => !_stop.Wait(t);
        while (true)
        {
            if (Look() is { } outcome)
                return outcome;
            if (!pause(Every))
                return PressOutcome.Discard;
        }
    }
}
