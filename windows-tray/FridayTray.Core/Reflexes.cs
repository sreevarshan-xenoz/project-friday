using System.Text.Json;
using System.Text.RegularExpressions;

namespace FridayTray.Core;

/// <summary>One rule as the Reflexes page lists it (<c>friday-ctl reflex list --json</c>).</summary>
public sealed record ReflexRule(
    string Id, string When, string Then, string Level, string State, string StateText,
    int Fired, int? AcceptPct, string LastFiredText);

/// <summary>The reflex switches and the rules.</summary>
public sealed record ReflexList(bool On, bool Stopped, bool Goals, string? Problem, IReadOnlyList<ReflexRule> Rules);

/// <summary>
/// The Reflexes page's commands. A button only ever <b>narrows</b> what FRIDAY does
/// (pause, turn off, read why): <see cref="RunsHere"/> says which commands the page may
/// run itself through friday-ctl. Everything that <b>widens</b> it (turn reflexes or goals
/// on, turn a rule on, remove a rule) needs a person at a terminal by design, so the page
/// opens a console window (<see cref="ConsoleCommandLine"/>) and friday-ctl's own guard
/// decides there. There is no way around that guard in here.
/// </summary>
public static class Reflexes
{
    /// <summary>The page's opening paragraph: what a reflex is and what works on Windows.</summary>
    public const string WindowsIntro =
        "A reflex is a rule you wrote: when something happens (a failing check, a calendar event, a mail that needs you), FRIDAY reacts the way you said, with no model in the middle. " +
        "On Windows the rules, their switches and the panic switch work; events from mail, calendar and forge are not delivered on this PC yet, so rules waiting for them do not fire. " +
        "Buttons that turn things down run right here; turning something on opens a console, so it is always you typing it.";

    /// <summary>The Reflexes switch's state line. After the panic switch is off again reflexes stay off until you turn them on.</summary>
    public static string SwitchState(ReflexList list) =>
        list.Stopped ? "off since the panic switch (turn them on again with the button)" : list.On ? "on" : "off";

    public static readonly string[] ListArgs = ["reflex", "list", "--json"];
    public static readonly string[] EventsArgs = ["reflex", "events"];
    public static readonly string[] PausesArgs = ["reflex", "pauses"];
    public static readonly string[] TurnOffArgs = ["reflex", "off"];
    public static readonly string[] GoalsOffArgs = ["reflex", "goals", "off"];

    // Narrowing: these run right here.
    public static string[] PauseArgs(string id) => ["reflex", "pause", RuleId(id), "1d"];
    public static string[] DisableArgs(string id) => ["reflex", "disable", RuleId(id)];
    public static string[] WhyArgs(string id) => ["reflex", "why", RuleId(id)];
    public static string[] ShadowReportArgs(string id) => ["reflex", "shadow-report", RuleId(id)];

    // Widening: these open a console.
    public static readonly string[] TurnOnArgs = ["reflex", "on"];
    public static readonly string[] GoalsOnArgs = ["reflex", "goals", "on"];
    public static string[] EnableArgs(string id) => ["reflex", "enable", RuleId(id)];
    public static string[] RemoveArgs(string id) => ["reflex", "remove", RuleId(id)];

    private static readonly Regex IdShape = new("^[a-z0-9-]{1,32}$", RegexOptions.CultureInvariant);
    private static readonly Regex PlainWord = new("^[a-z0-9-]+$", RegexOptions.CultureInvariant);

    /// <summary>A rule id, as friday-ctl allows them (1 to 32 of a-z, 0-9 and -).</summary>
    public static string RuleId(string id) =>
        IdShape.IsMatch(id) ? id : throw new ArgumentException("not a rule id", nameof(id));

    private static readonly HashSet<string> NarrowingVerbs = ["list", "stats", "events", "pauses", "pause", "disable", "why", "shadow-report", "off"];

    /// <summary>True for a command that only reads or narrows, which the page may run itself.</summary>
    public static bool RunsHere(IReadOnlyList<string> args) =>
        args.Count >= 2 && args[0] == "reflex"
        && (NarrowingVerbs.Contains(args[1]) || (args.Count == 3 && args[1] == "goals" && args[2] == "off"));

    /// <summary>
    /// The argument for <c>cmd.exe</c> that runs <c>friday-ctl</c> with a widening command
    /// and leaves the window open so its answer can be read. A command <see cref="RunsHere"/>
    /// accepts is refused (it needs no console), and every word must be plain (a-z, 0-9, -),
    /// so nothing reaches cmd's parser.
    /// </summary>
    public static string ConsoleCommandLine(string ctlPath, IReadOnlyList<string> args)
    {
        if (RunsHere(args))
            throw new ArgumentException("this one runs without a console", nameof(args));
        if (args.Count == 0 || args[0] != "reflex" || args.Any(a => !PlainWord.IsMatch(a)))
            throw new ArgumentException("not a reflex command", nameof(args));
        if (ctlPath.Contains('"') || ctlPath.Contains('%'))
            throw new ArgumentException("not a plain path", nameof(ctlPath));
        // cmd /k strips the outer pair of quotes, so the whole command sits inside one more.
        return $"/k \"\"{ctlPath}\" {string.Join(' ', args)}\"";
    }

    public static ReflexList? Parse(string? json)
    {
        if (string.IsNullOrWhiteSpace(json))
            return null;
        try
        {
            using var doc = JsonDocument.Parse(json);
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object || !root.TryGetProperty("rules", out var rules) || rules.ValueKind != JsonValueKind.Array)
                return null;
            string Text(JsonElement e, string key) =>
                e.TryGetProperty(key, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";
            int Num(JsonElement e, string key) =>
                e.TryGetProperty(key, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetInt32(out var n) ? n : 0;
            bool Flag(string key) =>
                root.TryGetProperty(key, out var v) && v.ValueKind == JsonValueKind.True;
            var list = new List<ReflexRule>();
            foreach (var r in rules.EnumerateArray().Where(r => r.ValueKind == JsonValueKind.Object))
            {
                var id = Text(r, "id");
                if (!IdShape.IsMatch(id))
                    continue;
                int? pct = r.TryGetProperty("accept_pct", out var p) && p.ValueKind == JsonValueKind.Number && p.TryGetInt32(out var n) ? n : null;
                list.Add(new ReflexRule(id, Text(r, "when"), Text(r, "then"), Text(r, "level"), Text(r, "state"),
                    Text(r, "state_text"), Num(r, "fired"), pct, Text(r, "last_fired_text")));
            }
            var problem = root.TryGetProperty("problem", out var pr) && pr.ValueKind == JsonValueKind.String ? pr.GetString() : null;
            return new ReflexList(Flag("on"), Flag("stopped"), Flag("goals"), problem, list);
        }
        catch (JsonException)
        {
            return null;
        }
    }

    /// <summary>The line under a rule: what it reacts to, what it does and how it is doing.</summary>
    public static string Describe(ReflexRule r) =>
        $"When {r.When}, {r.Then}. {(r.Level == "auto" ? "Automatic" : "Suggests first")} · fired {r.Fired} · accepted "
        + (r.AcceptPct is { } p ? $"{p}%" : "-") + $" · last fired {r.LastFiredText}";

    /// <summary>Which buttons a rule gets: pause and turn off run here; turn on opens a console.</summary>
    public static (bool Pause, bool TurnOff, bool TurnOn) Buttons(ReflexRule r) =>
        (r.State is not ("off" or "never"), r.State != "off", r.State != "on");
}
