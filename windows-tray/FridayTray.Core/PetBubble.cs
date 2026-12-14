namespace FridayTray.Core;

/// <summary>What a click on the pet does.</summary>
public enum PetClick { Ask, Why, Bubble }

/// <summary>Whether a long press on the pet may listen.</summary>
public enum PetTalkGate { Off, NotSetUp, Talk }

/// <summary>Why a held talk ended. Only a release or the time limit sends the words; every other end throws them away.</summary>
public enum PetHoldEnd { Release, Timeout, Escape, Private, Panic, SwitchOff, Hidden, Locked, TrayExit, SecondPress }

/// <summary>
/// The pet's typed-ask box and hold-to-talk (switch: <c>pet-bubble</c>, opt-in,
/// the same name, default and words as on Linux). With it on, a click on the
/// pet opens a small box beside it with one field; Enter asks, Esc or a click
/// away closes it. Pressing and holding the pet for the same 0.4 s as the hold
/// on Win+Y listens while the button is down (the very same listening as
/// Win+Y's: <c>friday-ctl listen hold</c>). The rules here are the parts that
/// are not UI.
/// </summary>
public static class PetBubble
{
    public const string SwitchName = "pet-bubble";

    /// <summary>The field's accessible name and the box's heading.</summary>
    public const string BoxName = "Ask FRIDAY";

    public const string Placeholder = "Ask FRIDAY…";

    /// <summary>The small microphone on the pet while it listens (a shape, not colour alone).</summary>
    public const string ListeningName = "Listening";

    /// <summary>What the pet is called where a message says "hold ...".</summary>
    public const string Key = "the pet";

    /// <summary>The same press as the hold on Win+Y, and as FRIDAY Shell's pet.</summary>
    public static TimeSpan HoldTime => Listening.HoldDelay;

    /// <summary>`friday-ctl listen hold` stops by itself after this long, and so does the pet.</summary>
    public static readonly TimeSpan MaxHold = TimeSpan.FromSeconds(30);

    public static string FlagFile(Paths p) => Path.Combine(p.ConfigDir, SwitchName);

    /// <summary>Off until its flag file exists, and off whenever the switch is in the off list.</summary>
    public static bool IsOn(IReadOnlyDictionary<string, string> env, bool flagExists) =>
        flagExists && AppSettings.FeatureOn(env, SwitchName);

    /// <summary>
    /// A plain click: the why card while the pet holds the failure mark, else the typed box with
    /// the switch on, else the usual ask box (as before the switch).
    /// </summary>
    public static PetClick Click(bool bubbleOn, bool marked) =>
        marked ? PetClick.Why : bubbleOn ? PetClick.Bubble : PetClick.Ask;

    /// <summary>The question typed into the box: trimmed, and null when there is nothing to send.</summary>
    public static string? Question(string? typed)
    {
        var q = (typed ?? "").Trim();
        return q.Length == 0 ? null : q;
    }

    /// <summary>
    /// May a long press listen? Not without the switch, not with Hold to talk turned off (the
    /// press is then a click), and not before voice is set up (it then says so).
    /// </summary>
    public static PetTalkGate Gate(bool bubbleOn, bool holdToTalkOn, bool voiceInstalled) =>
        !bubbleOn || !holdToTalkOn ? PetTalkGate.Off : voiceInstalled ? PetTalkGate.Talk : PetTalkGate.NotSetUp;

    /// <summary>
    /// The surroundings that end a held talk, or null when it may go on. Private mode and panic
    /// come first: they win over every grant.
    /// </summary>
    public static PetHoldEnd? Blocker(PetSurroundings s, bool bubbleOn)
    {
        if (s.Private)
            return PetHoldEnd.Private;
        if (s.Panicked)
            return PetHoldEnd.Panic;
        if (!bubbleOn || !s.SwitchOn)
            return PetHoldEnd.SwitchOff;
        if (s.Locked)
            return PetHoldEnd.Locked;
        if (s.FullScreen || s.Quiet)
            return PetHoldEnd.Hidden;
        return null;
    }

    /// <summary>Only letting go (or the time limit, as with Win+Y) sends what was said.</summary>
    public static bool Sends(PetHoldEnd end) => end is PetHoldEnd.Release or PetHoldEnd.Timeout;
}

/// <summary>
/// One held talk on the pet. It ends exactly once, whatever ends it, and ending it any way
/// but letting go cancels <see cref="Discard"/>, which kills the listener so nothing is
/// transcribed or asked. It owns no timer: the caller asks <see cref="Poll"/> from the same
/// 30 ms loop the hold on Win+Y already runs.
/// </summary>
public sealed class PetHold
{
    private CancellationTokenSource _discard = new();
    private DateTime _started;

    public bool Active { get; private set; }

    /// <summary>Why the last one ended (null while one is active).</summary>
    public PetHoldEnd? Reason { get; private set; }

    /// <summary>Cancelled when the talk ends in any way that must not send the words.</summary>
    public CancellationToken Discard => _discard.Token;

    /// <summary>Starts a talk. A press while one is active ends it instead (and does not start another).</summary>
    public bool Begin(DateTime nowUtc)
    {
        if (Active)
        {
            End(PetHoldEnd.SecondPress);
            return false;
        }
        _discard.Dispose();
        _discard = new CancellationTokenSource();
        Active = true;
        Reason = null;
        _started = nowUtc;
        return true;
    }

    /// <summary>Ends the active talk (true), or does nothing (false).</summary>
    public bool End(PetHoldEnd why)
    {
        if (!Active)
            return false;
        Active = false;
        Reason = why;
        if (!PetBubble.Sends(why))
            _discard.Cancel();
        return true;
    }

    /// <summary>
    /// Once per turn of the hold loop: the button, the Esc key, what the surroundings say (null
    /// when they were not looked at this turn) and the clock. Returns whether it goes on.
    /// </summary>
    public bool Poll(bool buttonDown, bool escapeDown, PetHoldEnd? blocker, DateTime nowUtc)
    {
        if (!Active)
            return false;
        // The surroundings first: private mode or panic must not send what was said, even on a release.
        if (blocker is { } b)
            End(b);
        else if (escapeDown)
            End(PetHoldEnd.Escape);
        else if (!buttonDown)
            End(PetHoldEnd.Release);
        else if (nowUtc - _started >= PetBubble.MaxHold)
            End(PetHoldEnd.Timeout);
        return Active;
    }
}
