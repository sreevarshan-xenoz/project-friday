namespace FridayTray.Core;

/// <summary>
/// The pet leans toward the pointer (switch: <c>pet-gaze</c>, opt-in, the same name and default as on Linux).
/// The pets are flat pictures with no separate head, so the "head turn" is the whole picture leaning a few
/// degrees about its feet toward the side the pointer is on, eased, and upright again when the pointer leaves.
/// It uses only the mouse messages the pet's own window already gets, so it sees the pointer over the pet
/// and nowhere else: no hook, no <c>GetCursorPos</c>, no timer. The rule from where the pointer is to degrees
/// is FRIDAY Shell's (the link's PetGaze.qml), and a test keeps the two equal. The rules here are the parts
/// that are not UI.
/// </summary>
public static class PetGaze
{
    public const string SwitchName = "pet-gaze";

    /// <summary>The most it leans, in degrees (a clockwise lean is positive: the pointer is to the right).</summary>
    public const int MaxDegrees = 7;

    /// <summary>A pointer this close to the middle (a tenth of the half width) is straight ahead; from 60% of the half width outward it is the full lean.</summary>
    public const double DeadZone = 0.1, FullAt = 0.6;

    /// <summary>How long the lean takes to ease, in milliseconds (FRIDAY Shell's <c>Theme.fast</c>).</summary>
    public const int EaseMs = 140;

    public static string FlagFile(Paths p) => Path.Combine(p.ConfigDir, SwitchName);

    /// <summary>Off until its flag file exists, and off whenever the switch is in the off list.</summary>
    public static bool IsOn(IReadOnlyDictionary<string, string> env, bool flagExists) =>
        flagExists && AppSettings.FeatureOn(env, SwitchName);

    /// <summary>
    /// Whole degrees of lean for a pointer <paramref name="x"/> px from the pet's left edge over a pet <paramref name="width"/> px wide:
    /// 0 near the middle, up to <see cref="MaxDegrees"/> either way, whole degrees so the picture is redrawn at most fifteen distinct ways.
    /// A width that is not above 0, or anything that is not a number, is 0.
    /// </summary>
    public static int Lean(double x, double width)
    {
        if (!(width > 0))
            return 0;
        var half = width / 2;
        var d = (x - half) / half;
        if (!(Math.Abs(d) >= DeadZone))
            return 0;
        var degrees = (int)Math.Round(Math.Min(1, Math.Abs(d) / FullAt) * MaxDegrees, MidpointRounding.AwayFromZero);
        return d < 0 ? -degrees : degrees;
    }

    /// <summary>Does this look sit still facing you (idle, think, happy, or the baby's one sheet, awake)? A walk, a trick or sleep does not.</summary>
    public static bool Sits(PetLook look) =>
        look.Sheet is "idle" or "think" or "happy" or "baby/idle" && !(look.Baby && look.Frame == PetLiving.BabyClosed);

    /// <summary>
    /// May the pet lean now? Only with the switch on and Windows' animations on, and not in the private pose, as an egg, while it holds an
    /// approval, listens, is pressed or dragged, nor while it walks, does a trick or sleeps (<paramref name="sits"/>).
    /// </summary>
    public static bool May(bool switchOn, bool motion, bool privatePose, bool egg, bool holding, bool listening, bool pressed, bool sits) =>
        switchOn && motion && !privatePose && !egg && !holding && !listening && !pressed && sits;
}
