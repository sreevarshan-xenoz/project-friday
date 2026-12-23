namespace FridayTray.Core;

/// <summary>What a talk-key press is, as far as is known.</summary>
public enum PressVerdict { Open, Hold, Tap }

/// <summary>
/// Record at press (switch <c>listen-at-press</c>): the microphone opens at the key press, before
/// anyone knows whether it is a tap or a hold. Who says which: only a release can say "tap", by its
/// own clock (the key-up event's time against the key-down event's, both read from the events and
/// not from when this program got round to them: a slow machine never turns a hold into a tap).
/// The delay timer, or a recorder that started late, can only say "hold". A release before the
/// delay is over is a tap even if a late timer already claimed hold; a release at or after it is a
/// hold. Times are the event clock in milliseconds (<c>GetMessageTime</c> and the keyboard hook's
/// <c>time</c>, wrapping every 49 days: compared as a difference).
/// </summary>
public sealed class PressDecision
{
    private readonly uint _pressMs;
    private readonly uint _delayMs;

    public PressDecision(uint pressMs, TimeSpan delay)
    {
        _pressMs = pressMs;
        _delayMs = (uint)delay.TotalMilliseconds;
    }

    /// <summary>The verdict so far; <see cref="Final"/> once a release has spoken.</summary>
    public PressVerdict Verdict { get; private set; } = PressVerdict.Open;

    public bool Final { get; private set; }

    /// <summary>
    /// The timer's claim, or a recorder that started late (late means nothing here): hold, unless
    /// the release has already said otherwise.
    /// </summary>
    public PressVerdict ClaimHold()
    {
        if (!Final)
            Verdict = PressVerdict.Hold;
        return Verdict;
    }

    /// <summary>The release, at <paramref name="releaseMs"/> by the event clock: a tap before the delay is over, a hold from then on. It replaces a claim.</summary>
    public PressVerdict Release(uint releaseMs)
    {
        if (Final)
            return Verdict;
        // A time from before the press (clocks that disagree by a tick) is no time at all.
        var elapsed = unchecked(releaseMs - _pressMs);
        if (elapsed > int.MaxValue)
            elapsed = 0;
        Verdict = elapsed < _delayMs ? PressVerdict.Tap : PressVerdict.Hold;
        Final = true;
        return Verdict;
    }

    /// <summary>
    /// Whether the microphone may open at the press: the switch is on, the panic switch is off (a
    /// held key opens no microphone then), and voice is set up. A Bluetooth or unknown microphone
    /// is not decided here: <c>friday-ctl listen hold --at-press</c> waits for the hold itself.
    /// </summary>
    public static bool OpensAtPress(bool switchOn, bool panicOn, bool voiceInstalled) =>
        switchOn && !panicOn && voiceInstalled;
}
