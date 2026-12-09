namespace FridayTray.Core;

using System.Text.Json;
using System.Text.RegularExpressions;

/// <summary>One step the agent firewall held, from `friday-ctl agent-held --json` (secrets already masked).</summary>
public sealed record HeldStep(long Ts, string Agent, string Command, string Why, bool Keys, bool Never)
{
    /// <summary>Only the newest held step can be let through, and never one on FRIDAY's never-run list.</summary>
    public bool CanAllow(int index) => index == 0 && !Never && Command.Length > 0;
}

/// <summary>An "always allow" rule, numbered as `friday-ctl agent-allow --list` numbers it.</summary>
public sealed record AllowRule(int Number, string Rule);

/// <summary>Reads what friday-ctl prints about held steps and allow rules.</summary>
public static class AgentHeld
{
    /// <summary>The held steps, newest first. Anything that is not the expected JSON gives none.</summary>
    public static IReadOnlyList<HeldStep> ParseHeld(string json)
    {
        var steps = new List<HeldStep>();
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind != JsonValueKind.Array)
                return steps;
            foreach (var e in doc.RootElement.EnumerateArray())
            {
                if (e.ValueKind != JsonValueKind.Object)
                    continue;
                steps.Add(new HeldStep(
                    e.TryGetProperty("ts", out var ts) && ts.TryGetInt64(out var t) ? t : 0,
                    Str(e, "agent"),
                    Str(e, "command"),
                    Str(e, "why"),
                    Bool(e, "keys"),
                    Bool(e, "never")));
            }
        }
        catch (JsonException)
        {
            steps.Clear();
        }
        return steps;
    }

    /// <summary>The numbered global rules in `agent-allow --list` output ("1  git push *"); the project's own "-" lines and the empty-list sentence are skipped.</summary>
    public static IReadOnlyList<AllowRule> ParseRules(string listOutput)
    {
        var rules = new List<AllowRule>();
        foreach (var line in listOutput.Split('\n'))
        {
            var m = Regex.Match(line.TrimEnd('\r'), @"^(\d+)\s+(.+)$");
            if (m.Success)
                rules.Add(new AllowRule(int.Parse(m.Groups[1].Value), m.Groups[2].Value));
        }
        return rules;
    }

    private static string Str(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";

    private static bool Bool(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.True;
}
