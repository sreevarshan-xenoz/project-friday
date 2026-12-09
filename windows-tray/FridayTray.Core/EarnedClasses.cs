namespace FridayTray.Core;

/// <summary>
/// The kinds of step FRIDAY was let do without asking because they went well
/// (<c>earned-trust.conf</c> in the config folder, one <c>class unix-time</c> per
/// line, written when you say yes to the suggestion). Only the four reversible
/// classes exist; a spending, sending, deleting or installing word written
/// there is ignored.
/// </summary>
public static class EarnedClasses
{
    public static readonly IReadOnlyDictionary<string, string> Labels = new Dictionary<string, string>
    {
        ["open-app"] = "open apps",
        ["windows"] = "move and focus windows",
        ["sound-display"] = "adjust volume, brightness and media",
        ["new-file"] = "write new files",
    };

    /// <summary>The earned classes in <paramref name="conf"/>, in file order, with their labels.</summary>
    public static IReadOnlyList<(string Class, string Label)> Parse(string conf)
    {
        var seen = new HashSet<string>();
        var list = new List<(string, string)>();
        foreach (var raw in conf.Split('\n'))
        {
            var line = raw.Split('#')[0].Trim();
            var word = line.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries).FirstOrDefault();
            if (word is not null && Labels.TryGetValue(word, out var label) && seen.Add(word))
                list.Add((word, label));
        }
        return list;
    }

    public static IReadOnlyList<(string Class, string Label)> Load(Paths paths)
    {
        var file = Path.Combine(paths.ConfigDir, "earned-trust.conf");
        return File.Exists(file) ? Parse(File.ReadAllText(file)) : Array.Empty<(string, string)>();
    }
}
