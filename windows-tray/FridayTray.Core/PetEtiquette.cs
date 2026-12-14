namespace FridayTray.Core;

/// <summary>
/// The desktop pet's private pose (switch: <c>pet-etiquette</c>, opt-in, the same name and default as
/// on Linux). Without it the pet steps aside in private mode, as before. With it on, the pet stays on
/// screen in a still, dimmed pose with its eyes closed and a small lock, and is inert: it asks nothing,
/// takes nothing, plays nothing and holds nothing. Panic, a full-screen app, the lock screen and being
/// sent away still hide it. It draws the same picture FRIDAY Shell does (Cookie's idle sheet, the frame
/// with the eyes shut, or the baby's); the rules are the parts that are not UI.
/// </summary>
public static class PetEtiquette
{
    public const string SwitchName = "pet-etiquette";

    /// <summary>The frame of Cookie's idle sheet with the eyes closed (FRIDAY Shell's closedFrame for cookie), and the baby's (babyClosed).</summary>
    public const int ClosedFrame = 20, BabyClosedFrame = PetLiving.BabyClosed;

    /// <summary>How faint the private pose is (FRIDAY Shell's 0.55).</summary>
    public const double Dim = 0.55;

    /// <summary>The lock's name for screen readers, and what UI Automation reads on the sprite.</summary>
    public const string LockName = "Private mode is on";
    public const string PoseStatus = "private, eyes closed";

    public static string FlagFile(Paths p) => Path.Combine(p.ConfigDir, SwitchName);

    /// <summary>Off until its flag file exists, and off whenever the switch is in the off list.</summary>
    public static bool IsOn(IReadOnlyDictionary<string, string> env, bool flagExists) =>
        flagExists && AppSettings.FeatureOn(env, SwitchName);

    /// <summary>
    /// Is the pet shown in its private pose? Private mode with the switch on, and nothing that hides
    /// it (panic first: it wins over everything).
    /// </summary>
    public static bool PrivatePose(PetSurroundings s, bool switchOn) =>
        switchOn && s.SwitchOn && s.Private && !s.Panicked && !s.FullScreen && !s.Locked && !s.Quiet;

    /// <summary>What the window draws in the private pose: one still frame, eyes shut, faint (the closed frame is the pet's own: <see cref="PetChoice.ClosedFrame"/>).</summary>
    public static PetLook Look(bool baby, bool flip, string pet = PetChoice.Cookie) => new(
        baby ? "baby/idle" : "idle", PetLiving.Cell(baby ? "baby/idle" : "idle"), Playing: false, Loop: false,
        baby ? BabyClosedFrame : PetChoice.ClosedFrame(pet), flip, baby, Scarf: false, Dim, FrameMs: 100, WalkTo: null);
}
