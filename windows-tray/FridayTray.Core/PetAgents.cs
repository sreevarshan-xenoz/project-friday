namespace FridayTray.Core;

/// <summary>What the pet's agent badge says: nothing, a coding agent running, or one that needs the person.</summary>
public enum PetAgentKind { None, Running, Waiting }

/// <summary>The badge: what it is, how many agents it stands for, and its name for screen readers.</summary>
public readonly record struct PetAgentBadge(PetAgentKind Kind, int Count, string Name)
{
    public static PetAgentBadge None => new(PetAgentKind.None, 0, "");
}

/// <summary>What one look at the runs brings: the badge now, and a line the pet may say (agent news).</summary>
public readonly record struct PetAgentNews(PetAgentBadge Badge, string? Line);

/// <summary>
/// The coding agents FRIDAY runs, on the desktop pet (switch: <c>pet-agents</c>, the Linux switch with its default:
/// on, and the pet itself is opt-in). A run that waits for the person's OK shows a small "!" and the pet says
/// which agent waits ("claude is waiting for you"); a run that ends says so once ("opencode is done", or
/// "opencode stopped"). Linux reads two small files the daemon keeps beside its state (<c>agents-waiting</c>,
/// <c>agents-done</c>); the tray reads the run records it already reads on its own status tick, so these are
/// the same facts. Beyond Linux, which draws nothing for a run that is only going, a running agent has its own
/// quiet badge and a count shows when several are waiting or running. Nothing is read but the run's own record
/// (the agent's name and its state), never the agent's work. The rules here are the parts that are not UI.
/// </summary>
public static class PetAgents
{
    public const string SwitchName = "pet-agents";

    /// <summary>The longest agent name drawn or spoken (a longer one is cut), so a bubble stays short.</summary>
    public const int NameChars = 20;

    /// <summary>On unless it is in the off list (Linux's default); the pet itself is opt-in.</summary>
    public static bool IsOn(IReadOnlyDictionary<string, string> env) => AppSettings.FeatureOn(env, SwitchName);

    /// <summary>The agent's name as shown: one line, no control characters, at most <see cref="NameChars"/>.</summary>
    public static string Clean(string? agent)
    {
        var t = new string((agent ?? "").Where(c => !char.IsControl(c)).ToArray()).Trim();
        t = string.Join(' ', t.Split(' ', StringSplitOptions.RemoveEmptyEntries));
        if (t.Length == 0)
            return "An agent";
        return t.Length <= NameChars ? t : t[..NameChars].TrimEnd();
    }

    /// <summary>
    /// The badge for these runs: a waiting run wins over a running one. The name says who (one waiting) or how many.
    /// </summary>
    public static PetAgentBadge Badge(IEnumerable<AgentRun> runs)
    {
        var all = runs.Where(r => AgentRuns.IsValidId(r.Id)).ToList();
        var waiting = all.Where(r => r.IsWaiting).ToList();
        if (waiting.Count > 0)
            return new(PetAgentKind.Waiting, waiting.Count,
                waiting.Count == 1 ? Clean(waiting[0].Agent) + " is waiting for you" : $"{waiting.Count} coding agents are waiting for you");
        var running = all.Count(r => r.Status == "running");
        return running switch
        {
            0 => PetAgentBadge.None,
            1 => new(PetAgentKind.Running, 1, "1 coding agent is running"),
            _ => new(PetAgentKind.Running, running, $"{running} coding agents are running"),
        };
    }

    /// <summary>What the badge shows on its face: "!" for one that waits, the number for several, none for a lone runner (a small play mark is drawn).</summary>
    public static string Face(PetAgentBadge b) => b.Kind switch
    {
        PetAgentKind.Waiting => b.Count > 1 ? Math.Min(b.Count, 9).ToString() : "!",
        PetAgentKind.Running => b.Count > 1 ? Math.Min(b.Count, 9).ToString() : "",
        _ => "",
    };

    /// <summary>The line for a run that waits (Linux's words).</summary>
    public static string WaitingLine(string? agent) => Clean(agent) + " is waiting for you";

    /// <summary>The line for a run that ended (Linux's words): done, or stopped.</summary>
    public static string EndedLine(string? agent, bool failed) => Clean(agent) + (failed ? " stopped" : " is done");

    /// <summary>
    /// Where the badge may be drawn: on screen, not in the private pose, and not before the pet has anything to say
    /// (the pet's own visibility rules decide whether the window is there at all).
    /// </summary>
    public static bool Shown(bool switchOn, bool privatePose) => switchOn && !privatePose;
}

/// <summary>
/// Looks at the runs on every status tick and keeps what changed: the first look only notes who ended (a run that
/// ended before the tray started is not news, as Linux ignores the file it finds at start); a waiting agent is
/// said once when it starts to wait (or another one does); an agent that ends is said once. It owns no timer.
/// </summary>
public sealed class PetAgentWatch
{
    private readonly Dictionary<string, string> _known = new(StringComparer.Ordinal);
    private string _waiting = "";
    private bool _seen;

    /// <summary>Forget everything (the switch went off or the pet is gone): the next look is a first look again.</summary>
    public void Reset()
    {
        _known.Clear();
        _waiting = "";
        _seen = false;
    }

    public PetAgentNews Update(IReadOnlyList<AgentRun> runs)
    {
        var badge = PetAgents.Badge(runs);
        string? line = null;
        // Who waits: the first run that does (the runs come newest first).
        var waiting = runs.FirstOrDefault(r => AgentRuns.IsValidId(r.Id) && r.IsWaiting);
        var name = waiting is null ? "" : PetAgents.Clean(waiting.Agent);
        if (name != "" && name != _waiting)
            line = PetAgents.WaitingLine(waiting!.Agent);
        _waiting = name;
        // Who ended since the last look: only a run that was seen going or waiting counts, and the newest one is said.
        AgentRun? ended = null;
        foreach (var r in runs.Where(r => AgentRuns.IsValidId(r.Id)))
        {
            if (_seen && r.IsFinished && _known.TryGetValue(r.Id, out var before) && before is not ("done" or "failed")
                && (ended is null || (r.Ended ?? r.Started) >= (ended.Ended ?? ended.Started)))
                ended = r;
        }
        if (ended is not null)
        {
            line = PetAgents.EndedLine(ended.Agent, ended.Status == "failed");
        }
        _known.Clear();
        foreach (var r in runs.Where(r => AgentRuns.IsValidId(r.Id)))
            _known[r.Id] = r.Status;
        _seen = true;
        return new PetAgentNews(badge, line);
    }
}
