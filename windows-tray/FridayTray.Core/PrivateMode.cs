using System.Text.Json;

namespace FridayTray.Core;

/// <summary>
/// Whether private mode is on, read the way the daemon and `friday` read it, and
/// failing closed (a window title is shown to no model while it is on): the
/// FRIDAY_PRIVATE variable, then <c>friday.env</c>, then <c>state.json</c>. A
/// file that exists but cannot be read or understood counts as private; only a
/// missing file means "not private".
/// </summary>
public static class PrivateMode
{
    /// <summary>
    /// What turning private mode on also asks of <c>friday-ctl</c>: riff, the music player, stops a
    /// stream from the network (best effort). Null when private mode is turned off.
    /// </summary>
    public static string[]? KeepRiffLocalArgs(bool turningOn) => turningOn ? ["riff", "keep-local"] : null;

    /// <summary>Private mode as this install has it: its variable, <c>friday.env</c> and <c>state.json</c>.</summary>
    public static bool On(Paths paths) =>
        On(Environment.GetEnvironmentVariable("FRIDAY_PRIVATE"), paths.EnvFile, paths.StateFile);

    public static bool On(string? environmentValue, string envFile, string stateFile) =>
        IsOn(environmentValue) || EnvFileSaysPrivate(envFile) || StateFileSaysPrivate(stateFile);

    /// <summary>"1" or "true" in any case.</summary>
    public static bool IsOn(string? value) =>
        value is not null && (value == "1" || value.Equals("true", StringComparison.OrdinalIgnoreCase));

    /// <summary>
    /// Whether one <c>friday.env</c> line turns it on: <c>FRIDAY_PRIVATE=1</c> or
    /// <c>=true</c> in any case, with <c>export</c>, quotes or a trailing comment.
    /// </summary>
    public static bool LineSaysPrivate(string line)
    {
        line = line.Trim();
        if (line.StartsWith("export ", StringComparison.Ordinal))
            line = line[7..].TrimStart();
        var eq = line.IndexOf('=');
        if (eq < 0 || line[..eq].Trim() != "FRIDAY_PRIVATE")
            return false;
        var value = line[(eq + 1)..].Trim();
        if (value.Length > 0 && value[0] is '"' or '\'')
        {
            var end = value.IndexOf(value[0], 1);
            value = end < 0 ? value[1..] : value[1..end];
        }
        else
        {
            var hash = value.IndexOf('#');
            value = (hash < 0 ? value : value[..hash]).Trim();
        }
        return IsOn(value);
    }

    private static bool EnvFileSaysPrivate(string path)
    {
        try
        {
            if (!File.Exists(path))
                return false;
            return File.ReadAllText(path).Split('\n').Any(LineSaysPrivate);
        }
        catch (Exception)
        {
            return true; // exists, but can't be read
        }
    }

    private static bool StateFileSaysPrivate(string path)
    {
        try
        {
            if (!File.Exists(path))
                return false;
            using var doc = JsonDocument.Parse(File.ReadAllText(path));
            // As the daemon's own reader: no flag, a null or false: not private;
            // anything else (true, "true", 1) is.
            if (doc.RootElement.ValueKind != JsonValueKind.Object
                || !doc.RootElement.TryGetProperty("private", out var flag))
                return false;
            return flag.ValueKind is not (JsonValueKind.False or JsonValueKind.Null);
        }
        catch (Exception)
        {
            return true; // exists, but can't be read or understood
        }
    }
}
