namespace FridayTray.Core;

/// <summary>
/// Tri-state user consent for keyless free models that may log or train on
/// prompts (<c>free-training-ok</c> + <c>free-training-asked</c>).
/// </summary>
public enum FreeTrainingChoice
{
    Unset,
    Yes,
    No,
}

/// <summary>Buttons on the first-run prompt in the Welcome window.</summary>
public enum FreeTrainingPromptButton
{
    Yes,
    No,
    DecideLater,
}

/// <summary>
/// Pure state parsing, prompt visibility, and command mapping for the
/// "free models may train on prompts" choice on Windows.
/// </summary>
public static class FreeTraining
{
    public const string SwitchName = "free-training-ok";
    public const string AskedMarkerName = "free-training-asked";

    public const string PromptQuestion = "Allow free models that may train on your prompts?";

    public const string Disclaimer =
        "Free model providers may log your prompts and use them to improve their services. " +
        "FRIDAY sends them only what you type, never when private mode is on. " +
        "You can change this any time in Settings.";

    public const string YesButtonLabel = "Yes (fast)";
    public const string NoButtonLabel = "No (slower, named free models only)";
    public const string DecideLaterButtonLabel = "Decide later";

    public static readonly string[] StatusCtlArgs = ["free-models-train", "status"];
    public static readonly string[] YesCtlArgs = ["free-models-train", "yes"];
    public static readonly string[] NoCtlArgs = ["free-models-train", "no"];

    /// <summary>
    /// Parses the output of <c>friday-ctl free-models-train status</c> (or
    /// <c>yes</c>/<c>no</c>). Returns null when the output cannot be recognized.
    /// </summary>
    public static FreeTrainingChoice? ParseStatus(string? output)
    {
        if (string.IsNullOrWhiteSpace(output))
            return null;

        const string prefix = "Free models may train:";
        foreach (var raw in output.Split('\n'))
        {
            var line = raw.Trim();
            if (line.Length == 0)
                continue;
            if (!line.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
                continue;
            var rest = line[prefix.Length..].TrimStart();
            var tokenEnd = 0;
            while (tokenEnd < rest.Length && char.IsLetter(rest[tokenEnd]))
                tokenEnd++;
            var token = rest[..tokenEnd].ToLowerInvariant();
            return token switch
            {
                "yes" => FreeTrainingChoice.Yes,
                "no" => FreeTrainingChoice.No,
                "unset" => FreeTrainingChoice.Unset,
                _ => null,
            };
        }
        return null;
    }

    /// <summary>
    /// Parses <c>friday-ctl free-models-train status</c> output when the command
    /// succeeded, falling back to <paramref name="fallback"/> otherwise.
    /// </summary>
    public static FreeTrainingChoice ParseStatusOrDefault(
        bool ok,
        string? output,
        FreeTrainingChoice fallback = FreeTrainingChoice.Unset)
    {
        if (!ok)
            return fallback;
        return ParseStatus(output) ?? fallback;
    }

    /// <summary>
    /// Computes the tri-state choice from the local config flags, matching
    /// Rust's <c>free_training_choice_in</c>.
    /// </summary>
    public static FreeTrainingChoice FromState(
        bool switchFileExists,
        bool askedMarkerExists,
        IReadOnlyDictionary<string, string>? env = null,
        string? featuresOffFileText = null)
    {
        var envEnabled = env is null || AppSettings.FeatureOn(env, SwitchName);
        var fileEnabled = string.IsNullOrEmpty(featuresOffFileText)
            || !featuresOffFileText.Split('\n').Any(l => l.Trim() == SwitchName);
        if (envEnabled && fileEnabled && switchFileExists)
            return FreeTrainingChoice.Yes;
        if (askedMarkerExists)
            return FreeTrainingChoice.No;
        return FreeTrainingChoice.Unset;
    }

    /// <summary>Reads the local config state under <paramref name="paths"/>.</summary>
    public static FreeTrainingChoice ReadLocal(Paths paths, IReadOnlyDictionary<string, string>? env = null)
    {
        var switchExists = File.Exists(Path.Combine(paths.ConfigDir, SwitchName));
        var askedExists = File.Exists(Path.Combine(paths.ConfigDir, AskedMarkerName));
        var featuresOffPath = Path.Combine(paths.ConfigDir, "features-off");
        var featuresOffText = File.Exists(featuresOffPath) ? File.ReadAllText(featuresOffPath) : null;
        return FromState(switchExists, askedExists, env, featuresOffText);
    }

    /// <summary>
    /// Shows the one-time first-run prompt only when no answer has been saved
    /// (<see cref="FreeTrainingChoice.Unset"/>) and it hasn't been dismissed for now.
    /// </summary>
    public static bool ShouldShowPrompt(FreeTrainingChoice choice, bool dismissedForNow = false) =>
        choice == FreeTrainingChoice.Unset && !dismissedForNow;

    /// <summary>Maps a first-run prompt button to its <c>friday-ctl</c> arguments, or null for Decide later.</summary>
    public static string[]? CtlArgsFor(FreeTrainingPromptButton button) => button switch
    {
        FreeTrainingPromptButton.Yes => YesCtlArgs,
        FreeTrainingPromptButton.No => NoCtlArgs,
        FreeTrainingPromptButton.DecideLater => null,
        _ => null,
    };

    /// <summary>Maps the Settings toggle state to its <c>friday-ctl</c> arguments.</summary>
    public static string[] CtlArgsFor(bool allow) => allow ? YesCtlArgs : NoCtlArgs;

    public static bool IsAllowed(FreeTrainingChoice choice) => choice == FreeTrainingChoice.Yes;

    public static string DescribeState(FreeTrainingChoice choice) => choice switch
    {
        FreeTrainingChoice.Yes => "Current state: Yes (fast — Kilo router and keyless free models first)",
        FreeTrainingChoice.No => "Current state: No (slower, named free models only)",
        _ => "Current state: Not decided yet (named free models only)",
    };
}
