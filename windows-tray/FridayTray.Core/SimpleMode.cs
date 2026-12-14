namespace FridayTray.Core;

public sealed record SimpleModeResult(
    string EnvText,
    bool PlainLanguageFlag,
    string? SavedText,
    IReadOnlyList<string> Changed);

/// <summary>
/// "Simple mode" preset (switch: <c>simple-mode</c>): turns ON plain-language
/// answers and turns OFF advanced/developer-facing switches while remembering
/// only the switches it changed so turning it off restores them exactly.
/// Never touches safety switches, private mode, autonomy level, or keys.
/// </summary>
public static class SimpleMode
{
    public const string SwitchName = "simple-mode";
    public const string PlainLanguageSwitch = "plain-language";

    /// <summary>
    /// The developer/advanced switches turned off by Simple mode (MCP tools,
    /// coding-agent supervisor/hold UI, missions/standing tasks, and dev
    /// trace/report surfaces). Safety switches such as <c>agent-firewall</c>
    /// and <c>standing-reversible</c> are never listed here.
    /// </summary>
    public static readonly string[] OffSwitches =
    [
        "mcp-tools",
        "mcp-tools-on-demand",
        "question-card",
        "agent-holds-phone",
        "activity",
        "pet-agents",
        "escalation-ladder",
        "agent-resume",
        "agent-compare",
        "missions",
        "guard",
        "task-recipes",
        "event-tasks",
        "trace",
        "ask-timings",
        "usage-page",
        "research",
        "research-inbox",
        "self-card",
        "ledger",
    ];

    public static string FlagFile(Paths p) => Path.Combine(p.ConfigDir, SwitchName);

    public static string PlainLanguageFile(Paths p) => Path.Combine(p.ConfigDir, PlainLanguageSwitch);

    public static bool IsOn(IReadOnlyDictionary<string, string> env, bool flagExists) =>
        flagExists && AppSettings.FeatureOn(env, SwitchName);

    public static bool IsOn(Paths p, IReadOnlyDictionary<string, string> env) =>
        IsOn(env, File.Exists(FlagFile(p)));

    /// <summary>
    /// Names of the switches recorded in <paramref name="savedText"/> (in order).
    /// </summary>
    public static IReadOnlyList<string> ChangedSwitches(string? savedText)
    {
        if (string.IsNullOrWhiteSpace(savedText))
            return [];
        var changed = new List<string>();
        foreach (var raw in savedText.Split('\n'))
        {
            var line = raw.Trim();
            if (line.Length == 0)
                continue;
            var eq = line.IndexOf('=');
            var name = eq > 0 ? line[..eq].Trim() : line;
            if (name.Length > 0)
                changed.Add(name);
        }
        return changed;
    }

    /// <summary>
    /// Pure decision logic for turning Simple mode ON. Idempotent: when
    /// <paramref name="existingSavedText"/> is already present, the saved
    /// previous values are never overwritten.
    /// </summary>
    public static SimpleModeResult Apply(string envText, bool plainLanguageFlag, string? existingSavedText)
    {
        var nextEnv = AppSettings.WithFeature(envText, SwitchName, true);
        if (existingSavedText is not null)
        {
            nextEnv = AppSettings.WithFeature(nextEnv, PlainLanguageSwitch, true);
            foreach (var name in OffSwitches)
                nextEnv = AppSettings.WithFeature(nextEnv, name, false);
            return new SimpleModeResult(nextEnv, true, existingSavedText, ChangedSwitches(existingSavedText));
        }

        var env = EnvFile.Parse(nextEnv);
        var saved = new List<string>();
        var changed = new List<string>();

        var plainFeatureOn = AppSettings.FeatureOn(env, PlainLanguageSwitch);
        if (!plainLanguageFlag || !plainFeatureOn)
        {
            saved.Add(plainFeatureOn ? $"{PlainLanguageSwitch}=off" : $"{PlainLanguageSwitch}=disabled");
            changed.Add(PlainLanguageSwitch);
            nextEnv = AppSettings.WithFeature(nextEnv, PlainLanguageSwitch, true);
        }

        foreach (var name in OffSwitches)
        {
            if (AppSettings.FeatureOn(env, name))
            {
                saved.Add($"{name}=on");
                changed.Add(name);
                nextEnv = AppSettings.WithFeature(nextEnv, name, false);
            }
        }

        var savedText = saved.Count == 0 ? "" : string.Join('\n', saved) + '\n';
        return new SimpleModeResult(nextEnv, true, savedText, changed);
    }

    /// <summary>
    /// Pure decision logic for turning Simple mode OFF: restores only the
    /// switches saved in <paramref name="existingSavedText"/> to their exact
    /// previous values and clears the saved file (<see cref="SimpleModeResult.SavedText"/> = null).
    /// </summary>
    public static SimpleModeResult Restore(string envText, bool plainLanguageFlag, string? existingSavedText)
    {
        var nextEnv = AppSettings.WithFeature(envText, SwitchName, true);
        if (existingSavedText is null)
            return new SimpleModeResult(nextEnv, plainLanguageFlag, null, []);

        var nextPlainFlag = plainLanguageFlag;
        var restored = new List<string>();
        foreach (var raw in existingSavedText.Split('\n'))
        {
            var line = raw.Trim();
            if (line.Length == 0)
                continue;
            var eq = line.IndexOf('=');
            if (eq <= 0)
                continue;
            var name = line[..eq].Trim();
            var prev = line[(eq + 1)..].Trim();
            if (name.Length == 0)
                continue;

            if (name == PlainLanguageSwitch)
            {
                switch (prev)
                {
                    case "on":
                        nextPlainFlag = true;
                        nextEnv = AppSettings.WithFeature(nextEnv, name, true);
                        break;
                    case "disabled":
                        nextPlainFlag = false;
                        nextEnv = AppSettings.WithFeature(nextEnv, name, false);
                        break;
                    default:
                        nextPlainFlag = false;
                        nextEnv = AppSettings.WithFeature(nextEnv, name, true);
                        break;
                }
            }
            else
            {
                nextEnv = AppSettings.WithFeature(nextEnv, name, prev == "on");
            }
            restored.Add(name);
        }

        return new SimpleModeResult(nextEnv, nextPlainFlag, null, restored);
    }
}
