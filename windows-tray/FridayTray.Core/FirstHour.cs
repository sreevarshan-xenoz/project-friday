namespace FridayTray.Core;

/// <summary>One of the first three asks, and whether the person has asked it.</summary>
public sealed record FirstHourRow(string Question, bool Done);

/// <summary>
/// The Welcome window's "Your first three asks" card (switch: first-hour-card).
/// The questions are the starter chips' fixed strings. A row is ticked when the
/// same question is in the local ask history; nothing is read or sent until a
/// button is clicked. Skipping writes the same marker name as `friday
/// first-hour done` on Linux.
/// </summary>
public static class FirstHour
{
    private static string Marker(Paths paths) => Path.Combine(paths.StateDir, "first-hour-done");

    public static bool Skipped(Paths paths) => File.Exists(Marker(paths));

    public static void Skip(Paths paths)
    {
        Directory.CreateDirectory(paths.StateDir);
        File.WriteAllText(Marker(paths), "");
    }

    /// <summary>The three rows, or none when the switch is off or the card was skipped.</summary>
    public static IReadOnlyList<FirstHourRow> Rows(bool enabled, bool skipped, IEnumerable<string> history)
    {
        if (!enabled || skipped)
            return [];
        var asked = history.Select(h => h.Trim()).ToHashSet(StringComparer.OrdinalIgnoreCase);
        return StarterChips.Defaults.Select(q => new FirstHourRow(q, asked.Contains(q))).ToList();
    }
}
