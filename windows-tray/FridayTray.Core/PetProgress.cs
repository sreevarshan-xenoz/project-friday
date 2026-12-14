namespace FridayTray.Core;

/// <summary>
/// The pet's progress pips and result parcel (switch: <c>pet-progress</c>, opt-in, the same name,
/// default, words and rules as on Linux). While a goal runs, three small pips on the pet show the
/// stage of the phase the daemon publishes in <c>state.json</c> (never a percentage): one for
/// thinking (observe, attend, investigate), two for working (plan, simulate, execute), three for
/// checking (verify, reflect, consolidate, learn). They move on a phase change only, never go back
/// within a goal and are gone when it ends; an unknown or missing phase shows none. A goal that ends
/// well leaves a small parcel; a click opens the last answer, and it goes on a click, on the next ask
/// or after a minute. The rules here are the parts that are not UI.
/// </summary>
public static class PetProgress
{
    public const string SwitchName = "pet-progress";

    /// <summary>A parcel is kept this long (FRIDAY Shell's minute).</summary>
    public static readonly TimeSpan ParcelFor = TimeSpan.FromSeconds(60);

    public const int Pips = 3;
    public const string ParcelName = "FRIDAY finished: open the answer";

    private static readonly string[] Names = ["", "thinking", "working", "checking"];

    public static string FlagFile(Paths p) => Path.Combine(p.ConfigDir, SwitchName);

    /// <summary>Off until its flag file exists, and off whenever the switch is in the off list.</summary>
    public static bool IsOn(IReadOnlyDictionary<string, string> env, bool flagExists) =>
        flagExists && AppSettings.FeatureOn(env, SwitchName);

    /// <summary>How many pips a phase lights: 0 for a phase that is missing or unknown.</summary>
    public static int Stage(string? phase) => phase switch
    {
        "observe" or "attend" or "investigate" => 1,
        "plan" or "simulate" or "execute" => 2,
        "verify" or "reflect" or "consolidate" or "learn" => 3,
        _ => 0,
    };

    /// <summary>The pips' name for screen readers.</summary>
    public static string Name(int stage) => "Working: " + Names[Math.Clamp(stage, 0, Pips)];

    /// <summary>The tip when the pointer rests on them.</summary>
    public static string Tip(string? phase) => "Working: " + phase;

    /// <summary>
    /// Are the pips and the parcel drawn at all? Not while the pet is hidden (private mode, panic, a
    /// full-screen app, locked, sent away), away, holding an approval or listening.
    /// </summary>
    public static bool Shown(bool switchOn, PetSurroundings s, bool holdingApproval, bool listening, bool away) =>
        switchOn && DesktopPet.Visible(s) && !holdingApproval && !listening && !away;
}

/// <summary>
/// What the pips and the parcel show, from the goal the daemon reports on the tray's status tick: asking
/// again with the same state changes nothing, and it owns no timer (the parcel's age is checked on the tick).
/// </summary>
public sealed class PetPips
{
    private bool _was;
    private string _goal = "";

    /// <summary>How many pips are lit (0: none).</summary>
    public int Stage { get; private set; }

    /// <summary>A finished goal's parcel is waiting.</summary>
    public bool Parcel { get; private set; }

    private DateTime _parcelAt;

    /// <summary>
    /// The state as the tick read it. <paramref name="shown"/> is whether the pips may be drawn now; a goal that
    /// ends while they may not leaves no parcel (private mode, after panic, hidden).
    /// </summary>
    public void Update(bool switchOn, bool working, string goalId, string phase, string outcome, bool shown, DateTime now)
    {
        if (!switchOn)
        {
            Reset();
            return;
        }
        if (goalId != _goal)
        {
            _goal = goalId;
            Stage = 0;
        }
        Stage = working ? Math.Max(Stage, PetProgress.Stage(phase)) : 0;
        if (working)
            Parcel = false;
        else if (_was && shown && string.Equals(outcome, "completed", StringComparison.OrdinalIgnoreCase))
        {
            Parcel = true;
            _parcelAt = now;
        }
        _was = working;
        if (Parcel && now - _parcelAt > PetProgress.ParcelFor)
            Parcel = false;
    }

    /// <summary>The parcel was opened (or the pet went away): it is gone.</summary>
    public void Take() => Parcel = false;

    /// <summary>The switch went off or the pet closed: nothing is remembered.</summary>
    public void Reset()
    {
        Stage = 0;
        Parcel = false;
        _was = false;
        _goal = "";
    }
}
