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

    /// <summary>What the toggle asks of <c>friday-ctl</c> right after the marker: the ask in flight stops. Null when turning it off.</summary>
    public static string[]? CancelInFlightArgs(bool turningOn) => turningOn ? ["cancel"] : null;

    private static int _turning;

    /// <summary>
    /// The toggle's steps, in their order (K10): the marker in <c>friday.env</c> first (one atomic
    /// write), so the daemon, which reads it live, refuses new cloud, web and screen requests from
    /// now on; then the ask in flight is cancelled (turning on only); then the daemon starts again
    /// so its environment follows. What was already sent cannot be taken back.
    /// A second toggle while one runs is ignored (the tray menu and the settings window share this
    /// guard). Nothing here throws: the result says what happened. If anything after the marker
    /// fails, turning it on KEEPS the marker (cloud asks stay blocked until it is turned off), and
    /// the cancel is best effort: the restart ends what was running anyway.
    /// </summary>
    public static async Task<PrivateTurn> TurnAsync(string envFile, bool on, Func<Task> cancelInFlight, Action restart)
    {
        if (Interlocked.CompareExchange(ref _turning, 1, 0) != 0)
            return new PrivateTurn(PrivateTurnState.Ignored, null);
        try
        {
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(envFile)!);
                var tmp = envFile + ".tmp";
                File.WriteAllText(tmp, EnvFile.ForWrite(AppSettings.WithPrivate(File.Exists(envFile) ? File.ReadAllText(envFile) : "", on)));
                File.Move(tmp, envFile, overwrite: true);
            }
            catch (Exception e)
            {
                // Nothing changed: the setting is as it was.
                return new PrivateTurn(PrivateTurnState.NotWritten, e.Message);
            }
            if (on)
            {
                try
                {
                    await cancelInFlight();
                }
                catch (Exception)
                {
                    // Best effort: restarting the daemon ends whatever was running.
                }
            }
            try
            {
                restart();
            }
            catch (Exception e)
            {
                return new PrivateTurn(on ? PrivateTurnState.SetupFailed : PrivateTurnState.RestartFailed, e.Message);
            }
            return new PrivateTurn(PrivateTurnState.Done, null);
        }
        finally
        {
            Interlocked.Exchange(ref _turning, 0);
        }
    }

    /// <summary>Private mode as this install has it: its variable, <c>friday.env</c> and <c>state.json</c>.</summary>
    public static bool On(Paths paths) =>
        On(Environment.GetEnvironmentVariable("FRIDAY_PRIVATE"), paths.EnvFile, paths.StateFile);

    /// <summary>
    /// As <see cref="On(Paths)"/>, with <c>friday.env</c> already read (<paramref name="envText"/>): the file is not
    /// opened again. <c>state.json</c> is still read.
    /// </summary>
    public static bool On(Paths paths, string envText) =>
        IsOn(Environment.GetEnvironmentVariable("FRIDAY_PRIVATE"))
        || envText.Split('\n').Any(LineSaysPrivate)
        || StateFileSaysPrivate(paths.StateFile);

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

public enum PrivateTurnState
{
    Done,
    /// <summary>Another toggle was still running.</summary>
    Ignored,
    /// <summary>The marker could not be written: nothing changed.</summary>
    NotWritten,
    /// <summary>Turning on: the marker is in place but the daemon did not restart. The marker stays.</summary>
    SetupFailed,
    /// <summary>Turning off: the marker is gone but the daemon did not restart.</summary>
    RestartFailed,
}

/// <summary>What <see cref="PrivateMode.TurnAsync"/> did, and the sentence to tell the person.</summary>
public sealed record PrivateTurn(PrivateTurnState State, string? Why)
{
    /// <summary>The honest sentence for this result; never says private mode is off while the marker stays, and never that anything sent was recalled.</summary>
    public string Message(bool turnedOn) => State switch
    {
        PrivateTurnState.Done => turnedOn ? "Private mode is on: answers stay on this PC." : "Private mode is off.",
        PrivateTurnState.Ignored => "Private mode is still changing; try again in a moment.",
        PrivateTurnState.NotWritten => $"Private mode was not changed: friday.env could not be written ({Why}).",
        PrivateTurnState.SetupFailed =>
            $"Private mode setup failed: {Why}. Cloud asks stay blocked until you turn Private mode off.",
        _ => $"Private mode is off in the settings, but FRIDAY did not restart ({Why}). Restart FRIDAY from the tray.",
    };
}
