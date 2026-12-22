namespace FridayTray.Core;

/// <summary>
/// The timing contract's host stamps (FRIDAY Live I5). The tray says when it handed an ask on (the press:
/// the words and everything sent with them are ready, and the tray's own reading and lookups are done) and
/// when the call that shows the ask's first card (the "Thinking" card) returned. The daemon turns them into the
/// <c>press</c> stage (the press to the daemon getting the ask) and the <c>react</c> stage (the press to that card's
/// show call returning: not the pixel, which WPF draws a moment later) of <c>timings.jsonl</c>
/// (<c>friday-ctl timings</c>). Numbers only: no text, no title, no window name.
///
/// The clock is <see cref="Environment.TickCount64"/>, which on Windows is <c>GetTickCount64</c>: the
/// milliseconds since boot, on a counter that never goes back and that the daemon reads with the same call
/// (<c>timings::boot_ms_now</c>), so a stamp made here and the daemon's reading are comparable. Its step is
/// the system timer's (10 to 16 ms). Only the difference of two readings is used. The counter keeps counting
/// while the PC sleeps, so a sleep between the press and the daemon's reading adds its length to the
/// <c>press</c> and <c>react</c> of that ask (a sleep of a minute or more is ignored: the stamp is then older than
/// <see cref="MaxAgeMs"/>, here and at the daemon, which also ignores a stamp from the future). Never wall-clock time.
///
/// Stamped only where the time after it is FRIDAY's own, as on Linux: an ask sent from words already in hand
/// (the talk key once what was said is ready; a question typed into the pet's box, or a drop on the pet that was
/// confirmed, stamped after the tray's own file and guide lookups so those are not counted). Typing in the ask box
/// is the person's time, so a box ask has no press stage; a screen ask is no goal, a standing task is no press, and
/// the wake-word ask carries none yet. Off means off: with <c>ask-timings</c> off, in private mode or while panic
/// is on, nothing is stamped, and a <c>friday.env</c> that cannot be read stamps nothing.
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
    /// The stamp for this install now: <c>friday.env</c> is read once, and any failure to read it or the private
    /// state (a lock, a bad mode) means no stamp, never an exception out of the ask.
    /// </summary>
    public static long? TakeFor(Paths paths, long now)
    {
        try
        {
            var text = File.Exists(paths.EnvFile) ? File.ReadAllText(paths.EnvFile) : "";
            return Take(Allowed(EnvFile.Parse(text), PrivateMode.On(paths, text), PanicSwitch.On(paths)), now);
        }
        catch (Exception)
        {
            return null;
        }
    }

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
