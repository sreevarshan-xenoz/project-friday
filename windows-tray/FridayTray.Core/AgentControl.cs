namespace FridayTray.Core;

/// <summary>
/// FRIDAY in the coding agents you start yourself (switch: <c>agent-control</c>, opt-in, the same name and default
/// as on Linux). Off until its flag file exists in the config folder, which only the agent-hooks command of friday-ctl
/// writes when turned on (together with FRIDAY's hook lines in Claude Code's and agy's settings). While it is off nothing here
/// shows a prompt, a badge or a notification for a step in one of those sessions. Agents FRIDAY runs for you
/// (<c>friday agents run</c>) are not affected: they work without it and keep asking per step.
/// </summary>
public static class AgentControl
{
    public const string SwitchName = "agent-control";

    /// <summary>The request text the daemon records for a step held in the person's own session.</summary>
    public const string OwnSessionRequest = "a step in your own session";

    public static string FlagFile(Paths p) => Path.Combine(p.ConfigDir, SwitchName);

    /// <summary>
    /// Off until its flag file exists, and off whenever the switch is in the off list: the
    /// <c>features-off</c> file in the config folder (<paramref name="featuresOffFile"/> is its text) or
    /// <c>FRIDAY_FEATURES_OFF</c>, as the daemon reads them.
    /// </summary>
    public static bool IsOn(IReadOnlyDictionary<string, string> env, bool flagExists, string featuresOffFile = "") =>
        flagExists
        && AppSettings.FeatureOn(env, SwitchName)
        && !featuresOffFile.Split('\n').Any(l => l.Trim() == SwitchName);

    public static string FeaturesOffFile(Paths p) => Path.Combine(p.ConfigDir, "features-off");

    /// <summary>The runs to show prompts, badges and notifications for: without agent control, none of those held in your own sessions.</summary>
    public static IReadOnlyList<AgentRun> ForDisplay(IReadOnlyList<AgentRun> runs, bool controlOn) =>
        controlOn ? runs : runs.Where(r => r.Request != OwnSessionRequest).ToList();
}
