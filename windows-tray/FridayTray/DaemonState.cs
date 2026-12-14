using System.Text.Json;

namespace FridayTray;

/// <summary>
/// A glance at the daemon's state.json for the tray icon and tooltip:
/// offline (no file), stopped, working on a goal, or ready; and how the last
/// goal ended (the pet's failure mark reads it), and while one runs its phase and id (the pet's progress pips).
/// </summary>
internal sealed record DaemonState(string Mode, string Detail, bool Private = false,
    double LastCompletedMs = 0, string LastOutcome = "", string LastGoal = "", string Phase = "", string GoalId = "")
{
    public static DaemonState Read(string stateFile)
    {
        try
        {
            if (!File.Exists(stateFile))
                return new("offline", "FRIDAY is offline");
            using var fs = new FileStream(stateFile, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            using var doc = JsonDocument.Parse(fs);
            var root = doc.RootElement;
            var isPrivate = root.TryGetProperty("private", out var priv) && priv.ValueKind == JsonValueKind.True;
            var status = root.TryGetProperty("status", out var s) ? s.GetString() ?? "" : "";
            var (doneMs, outcome, lastGoal) = LastGoalOf(root);
            if (status != "running")
                return new("stopped", $"FRIDAY is {(status == "" ? "stopped" : status)}", isPrivate, doneMs, outcome, lastGoal);
            if (root.TryGetProperty("current", out var cur) && cur.ValueKind == JsonValueKind.Object
                && cur.TryGetProperty("active", out var active) && active.ValueKind == JsonValueKind.True)
            {
                var phase = cur.TryGetProperty("phase", out var ph) ? ph.GetString() : null;
                var goal = cur.TryGetProperty("goal", out var g) ? g.GetString() : null;
                var id = cur.TryGetProperty("id", out var i) && i.ValueKind == JsonValueKind.String ? i.GetString() ?? "" : "";
                return new("working", $"Working{(phase is null ? "" : " · " + phase)}{(goal is null ? "" : ": " + goal)}", isPrivate, doneMs, outcome, lastGoal, phase ?? "", id);
            }
            return new("ready", "FRIDAY is ready", isPrivate, doneMs, outcome, lastGoal);
        }
        catch (Exception e) when (e is IOException or JsonException or UnauthorizedAccessException)
        {
            return new("offline", "FRIDAY is offline");
        }
    }

    /// <summary>When the last goal ended (state.json last_goal.completed_ms), how, and what was asked.</summary>
    private static (double CompletedMs, string Outcome, string Goal) LastGoalOf(JsonElement root)
    {
        if (!root.TryGetProperty("last_goal", out var last) || last.ValueKind != JsonValueKind.Object)
            return (0, "", "");
        var ms = last.TryGetProperty("completed_ms", out var c) && c.ValueKind == JsonValueKind.Number && c.TryGetDouble(out var d) ? d : 0;
        var outcome = last.TryGetProperty("outcome", out var o) && o.ValueKind == JsonValueKind.String ? o.GetString() ?? "" : "";
        var goal = last.TryGetProperty("goal", out var g) && g.ValueKind == JsonValueKind.String ? g.GetString() ?? "" : "";
        return (ms, outcome, goal);
    }
}
