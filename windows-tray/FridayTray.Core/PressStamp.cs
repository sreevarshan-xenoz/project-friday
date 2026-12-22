namespace FridayTray.Core;

/// <summary>
/// The timing contract's host stamps (FRIDAY Live I5). The tray says when an ask's words were in hand
/// (the press) and when it first drew a card for it (the "Thinking" card or the first words), and the
/// daemon turns them into the <c>press</c> and <c>react</c> stages of <c>timings.jsonl</c>
/// (<c>friday-ctl timings</c>). Numbers only: no text, no title, no window name.
///
/// The clock is <see cref="Environment.TickCount64"/>, which on Windows is <c>GetTickCount64</c>: the
/// milliseconds since boot, on a counter that never goes back and that the daemon reads with the same call
/// (<c>timings::boot_ms_now</c>), so a stamp made here and the daemon's reading are comparable. Its step is
/// the system timer's (10 to 16 ms). Only the difference of two readings a moment apart is used, so it does
/// not matter what the counter does across a sleep; a stamp the daemon finds in the future or older than
/// a minute is ignored there (and here, <see cref="MaxAgeMs"/>). Never wall-clock time.
///
/// Stamped only where it is FRIDAY's own delay, as on Linux: an ask sent from words already in hand (the
/// talk key once what was said is ready, a question typed into the pet's box). Typing in the ask box is the
/// person's time, so a box ask has no press stage; a screen ask is no goal, a standing task is no press.
/// Off means off: with <c>ask-timings</c> off, in private mode or while panic is on, nothing is stamped.
/// </summary>
public static class PressStamp
{
    public const string SwitchName = "ask-timings";

    /// <summary>friday-ctl reads these and sends them as the goal's optional <c>press_boot_ms</c> and <c>shown_boot_ms</c>.</summary>
    public const string PressEnv = "FRIDAY_PRESS_BOOT_MS";
    public const string ShownEnv = "FRIDAY_SHOWN_BOOT_MS";

    /// <summary>The daemon ignores a stamp older than this.</summary>
    public const long MaxAgeMs = 60_000;

    /// <summary>The reading of the clock now (milliseconds since boot).</summary>
    public static long Now() => Environment.TickCount64;

    /// <summary>Whether anything may be stamped now: the switch is on, and neither private mode nor panic is.</summary>
    public static bool Allowed(IReadOnlyDictionary<string, string> env, bool privateOn, bool panicOn) =>
        !privateOn && !panicOn && AppSettings.FeatureOn(env, SwitchName);

    /// <summary>The stamp for words in hand now, or none when stamping is not allowed.</summary>
    public static long? Take(bool allowed, long now) => allowed ? now : null;

    /// <summary>
    /// What friday-ctl is given for one ask: the press, and the first card's stamp only with a press (a
    /// card alone has nothing to be measured from). Nothing when there is no press, or it is older than
    /// <see cref="MaxAgeMs"/> or from the future, or the card's stamp is from before it or the future.
    /// </summary>
    public static IReadOnlyList<KeyValuePair<string, string>> ForCtl(long? press, long? shown, long now)
    {
        if (press is not { } p || p < 0 || p > now || now - p > MaxAgeMs)
            return [];
        var env = new List<KeyValuePair<string, string>> { new(PressEnv, p.ToString(System.Globalization.CultureInfo.InvariantCulture)) };
        if (shown is { } s && s >= p && s <= now)
            env.Add(new(ShownEnv, s.ToString(System.Globalization.CultureInfo.InvariantCulture)));
        return env;
    }
}
