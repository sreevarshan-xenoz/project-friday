namespace FridayTray.Core;

/// <summary>What a talk-key press is, as far as is known.</summary>
public enum PressVerdict { Open, Hold, Tap }

/// <summary>
/// Record at press (switch <c>listen-at-press</c>): the microphone opens at the key press, before
/// anyone knows whether it is a tap or a hold. The rule, applied to one look at the ask key (no key
/// code is read and no hook is installed: FRIDAY asks Windows whether that one key is down): a key
/// that is not down is a tap (it was let go before the look; whether it was before the delay or the
/// look was late, no release time is known past the delay, so nothing is transcribed), a key that is
/// down at a look at or after the delay is a hold, and one that is down earlier is not decided yet.
/// Times are the tick clock in milliseconds (<c>GetMessageTime</c> and <c>Environment.TickCount</c>,
/// wrapping every 49 days: compared as a difference).
/// </summary>
public static class PressDecision
{
    /// <summary>What a look at the key, <paramref name="nowMs"/> by the tick clock, says about a press made at <paramref name="pressMs"/>.</summary>
    public static PressVerdict Look(uint pressMs, uint nowMs, TimeSpan delay, bool held)
    {
        if (!held)
            return PressVerdict.Tap;
        // A time from before the press (clocks that disagree by a tick) is no time at all.
        var elapsed = unchecked(nowMs - pressMs);
        if (elapsed > int.MaxValue)
            elapsed = 0;
        return elapsed >= (uint)delay.TotalMilliseconds ? PressVerdict.Hold : PressVerdict.Open;
    }

    /// <summary>
    /// Whether the microphone may open at the press: the switch is on, the panic switch is off (a
    /// held key opens no microphone then), and voice is set up. A Bluetooth or unknown microphone
    /// is not decided here: <c>friday-ctl listen hold --at-press</c> waits for the hold itself.
    /// </summary>
    public static bool OpensAtPress(bool switchOn, bool panicOn, bool voiceInstalled) =>
        switchOn && !panicOn && voiceInstalled;
}
