namespace FridayTray.Core;

/// <summary>
/// "Quiet preset" (switch: <c>quiet-preset</c>): turns OFF the switches by which
/// FRIDAY volunteers things (suggestion chips, offers, sounds) and remembers only
/// the ones it turned off, so turning it off puts back exactly those. Same list as
/// Linux's FRIDAY_QUIET_OFF, limited to the switches the tray has a row for. Never a
/// safety, trust or autonomy switch.
/// </summary>
public static class QuietPreset
{
    public const string SwitchName = "quiet-preset";

    public static readonly string[] OffSwitches =
    [
        "wish-list",
        "routine-offer",
        "suggestions",
        "starter-chips",
        "explain-error-chip",
        "propose-memories",
        "state-sounds",
        "pet-speech",
        "pet-reactions",
        "pet-eggs",
        "pet-life",
    ];

    public static string FlagFile(Paths p) => Path.Combine(p.ConfigDir, SwitchName);

    public static bool IsOn(IReadOnlyDictionary<string, string> env, bool flagExists) =>
        flagExists && AppSettings.FeatureOn(env, SwitchName);

    /// <summary>Turn on: switch off each listed switch that is on and note it as "name=on".
    /// Already on (saved text present): nothing more is saved or changed.</summary>
    public static (string EnvText, string SavedText) Apply(string envText, string? existingSavedText)
    {
        var next = AppSettings.WithFeature(envText, SwitchName, true);
        if (existingSavedText is not null)
            return (next, existingSavedText);
        var env = EnvFile.Parse(next);
        var saved = new List<string>();
        foreach (var name in OffSwitches)
        {
            if (!AppSettings.FeatureOn(env, name))
                continue;
            saved.Add($"{name}=on");
            next = AppSettings.WithFeature(next, name, false);
        }
        return (next, saved.Count == 0 ? "" : string.Join('\n', saved) + '\n');
    }

    /// <summary>Turn off: switch back on only what the preset turned off.</summary>
    public static string Restore(string envText, string? savedText)
    {
        var next = AppSettings.WithFeature(envText, SwitchName, true);
        foreach (var raw in (savedText ?? "").Split('\n'))
        {
            var line = raw.Trim();
            var eq = line.IndexOf('=');
            if (eq > 0 && line[(eq + 1)..].Trim() == "on")
                next = AppSettings.WithFeature(next, line[..eq].Trim(), true);
        }
        return next;
    }
}
