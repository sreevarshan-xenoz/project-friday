namespace FridayTray.Core;

/// <summary>What a press became.</summary>
public enum PressOutcome
{
    /// <summary>Let go before the delay: the ask box opens.</summary>
    Tap,
    /// <summary>Held past the delay: it listens.</summary>
    Hold,
    /// <summary>Ended by something other than the person's key (a lock, a secure desktop, sleep, a new press): nothing is asked, nothing is opened.</summary>
    Discard,
}

/// <summary>
/// Waits for a press's verdict (<see cref="PressDecision"/>) from what the tray can see, with every outside
/// thing handed in so a test can fake it: the key's state now, the event clock, whether the user's own desktop
/// is the one in front, and how to wait. A key-up event (from the keyboard hook) with its own time is the only
/// thing that can make the release's time; a press that is not held any more with no key-up event is never a
/// hold (a lock, a UAC prompt, a sleep or a hook Windows dropped makes no event): it is discarded when the
/// session was interrupted or the desktop is not the user's, and a tap otherwise.
/// </summary>
public sealed class PressArbiter
{
    private readonly PressDecision _decision;
    private readonly Func<bool> _held;
    private readonly Func<uint> _nowMs;
    private readonly Func<bool> _desktopIsUsers;
    private readonly Func<TimeSpan, Task> _wait;
    private readonly TaskCompletionSource<uint> _keyUp = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private readonly TaskCompletionSource _interrupted = new(TaskCreationOptions.RunContinuationsAsynchronously);

    public PressArbiter(PressDecision decision, Func<bool> held, Func<uint> nowMs, Func<bool> desktopIsUsers, Func<TimeSpan, Task>? wait = null)
    {
        _decision = decision;
        _held = held;
        _nowMs = nowMs;
        _desktopIsUsers = desktopIsUsers;
        _wait = wait ?? Task.Delay;
    }

    /// <summary>The ask key's key-up event, at its own time (the keyboard hook).</summary>
    public void KeyUp(uint ms) => _keyUp.TrySetResult(ms);

    /// <summary>The session was locked or disconnected, the machine is going to sleep, or a new press ended this one.</summary>
    public void Interrupt() => _interrupted.TrySetResult();

    public bool Interrupted => _interrupted.Task.IsCompleted;

    /// <param name="pressMs">When the key went down, by the event clock.</param>
    /// <param name="delay">How long a hold must last.</param>
    /// <param name="grace">How long a key that is no longer held may wait for its key-up event to be handled.</param>
    public async Task<PressOutcome> DecideAsync(uint pressMs, TimeSpan delay, TimeSpan grace)
    {
        if (Interrupted)
            return PressOutcome.Discard;
        if (_held())
        {
            var gone = unchecked(_nowMs() - pressMs);
            var left = gone > int.MaxValue ? delay : delay - TimeSpan.FromMilliseconds(gone);
            var first = await Task.WhenAny(_keyUp.Task, _interrupted.Task, _wait(left < TimeSpan.Zero ? TimeSpan.Zero : left));
            if (first == _interrupted.Task)
                return PressOutcome.Discard;
            if (first == _keyUp.Task)
                return Of(_decision.Release(await _keyUp.Task));
            // The delay is over with no key-up event: held now means a hold, unless it is not the user's desktop.
            if (_held())
                return _desktopIsUsers() ? Of(_decision.ClaimHold()) : PressOutcome.Discard;
        }
        // Not held, and no key-up event yet (it may be queued behind this): a bounded wait for it, never a clock reading.
        var late = await Task.WhenAny(_keyUp.Task, _interrupted.Task, _wait(grace));
        if (late == _keyUp.Task)
            return Of(_decision.Release(await _keyUp.Task));
        return late == _interrupted.Task || !_desktopIsUsers() ? PressOutcome.Discard : PressOutcome.Tap;
    }

    private static PressOutcome Of(PressVerdict verdict) => verdict == PressVerdict.Hold ? PressOutcome.Hold : PressOutcome.Tap;
}
