namespace FridayTray.Core;

/// <summary>One thing the pet holds for the person's yes or no: a coding agent's step that waits for them.</summary>
public sealed record PetApproval(string RunId, string Agent, string Folder, string Step, string Why)
{
    /// <summary>What the card showed; an answer is only taken while the run still waits on exactly this.</summary>
    public AgentPending Pending => new(Step, Why);

    /// <summary>The same question (the same run, the same step and reason).</summary>
    public string Key => RunId + "\n" + Step + "\n" + Why;
}

/// <summary>
/// The desktop pet holds a waiting approval (switch: <c>pet-approvals</c>, opt-in, the same name,
/// default, words and rules as on Linux). When a coding agent waits for the person's OK on a step
/// (the run FRIDAY records in <c>agents\&lt;id&gt;.json</c>, the same the tray's own prompt window answers),
/// the pet stops and holds a small envelope. A click opens a card: a word for the kind of step, the step
/// exactly as the agent gave it, and two buttons. Deny says no. Yes is a hold, never a click: greyed for
/// 0.6 seconds after the card opens, then one second of pressing while a ring fills; letting go, moving
/// off it or losing focus starts it over, Enter and Space never press it, and it approves exactly the
/// step the card showed. Esc or a click away closes the card and decides nothing. The pet offers no
/// spoken answer and no always-allow, and holds nothing in private mode, after panic or while it is
/// hidden. The answer goes the way the prompt window's does (<see cref="AgentRuns.Answer"/>). The rules
/// here are the parts that are not UI.
/// </summary>
public static class PetApprovals
{
    public const string SwitchName = "pet-approvals";

    /// <summary>Greyed this long after the card opens, so a click that carried over cannot approve; then one second of real time, whatever the motion setting.</summary>
    public static readonly TimeSpan ArmAfter = TimeSpan.FromMilliseconds(600), HoldFor = TimeSpan.FromMilliseconds(1000);

    public const string Deny = "Deny";
    public const string YesName = "Hold for one second to approve";
    public const string HoldHint = "Hold Yes for one second to approve. Esc closes this and decides nothing.";
    public const string More = "More below: scroll to read all of it";

    /// <summary>What the card's labels say for each kind of step; anything else "asks first".</summary>
    public const string Send = "Send as you", Delete = "Delete or overwrite", Install = "Install or sudo", AsksFirst = "Asks first";

    public static string FlagFile(Paths p) => Path.Combine(p.ConfigDir, SwitchName);

    /// <summary>Off until its flag file exists, and off whenever the switch is in the off list.</summary>
    public static bool IsOn(IReadOnlyDictionary<string, string> env, bool flagExists) =>
        flagExists && AppSettings.FeatureOn(env, SwitchName);

    /// <summary>The envelope's name for screen readers.</summary>
    public static string EnvelopeName(string kind) => "FRIDAY is waiting for your OK: " + kind + ". Open the card";

    /// <summary>The card's name for screen readers.</summary>
    public static string CardName(string kind) => "Approval waiting: " + kind;

    /// <summary>
    /// The runs that wait for a yes or no, the one that has waited longest first (a run that asks a
    /// question wants words, not a yes, and stays with the prompt window). Nothing is read but the run's
    /// own record.
    /// </summary>
    public static IReadOnlyList<PetApproval> Waiting(IEnumerable<AgentRun> runs) =>
        runs.Where(r => r.IsWaiting && !r.IsQuestion && AgentRuns.IsValidId(r.Id) && !string.IsNullOrWhiteSpace(r.Pending?.Step))
            .OrderBy(r => r.Started).ThenBy(r => r.Id, StringComparer.Ordinal)
            .Select(r => new PetApproval(r.Id, r.Agent, r.Folder, r.Pending!.Step, r.Pending.Why))
            .ToList();

    /// <summary>
    /// Does the pet hold it? Only while the pet is on screen at all: not in private mode, after panic,
    /// behind a full-screen app, while locked or sent away (the prompt window still has the question then).
    /// </summary>
    public static bool Holds(bool switchOn, PetSurroundings s, int waiting) =>
        switchOn && waiting > 0 && DesktopPet.Visible(s);

    /// <summary>
    /// May the hold approve now? Only with the pet holding the very question the card shows, the card open
    /// and armed, and the button still down when the second is up.
    /// </summary>
    public static bool MayApprove(bool holding, bool cardOpen, bool armed, bool sameQuestion, bool pressed) =>
        holding && cardOpen && armed && sameQuestion && pressed;

    /// <summary>
    /// A word for what the step is. The same sorting FRIDAY's confirmation does on Linux, by the program
    /// the step starts with; a step that is none of them "asks first".
    /// </summary>
    public static string Kind(string step)
    {
        var words = (step ?? "").Trim().Split([' ', '\t', '\r', '\n'], StringSplitOptions.RemoveEmptyEntries);
        if (words.Length == 0)
            return AsksFirst;
        var prog = words[0].Replace('\\', '/');
        prog = prog[(prog.LastIndexOf('/') + 1)..].ToLowerInvariant();
        if (prog.EndsWith(".exe", StringComparison.Ordinal))
            prog = prog[..^4];
        var rest = " " + string.Join(' ', words.Skip(1)).ToLowerInvariant() + " ";
        switch (prog)
        {
            case "sudo" or "su" or "doas" or "pkexec" or "run0" or "runas" or "systemctl" or "crontab" or "schtasks":
                return Install;
            case "pacman" or "yay" or "paru" or "apt" or "apt-get" or "dnf" or "zypper" or "flatpak" or "snap" or "brew" or "pip" or "pip3"
                or "pipx" or "gem" or "npm" or "pnpm" or "yarn" or "cargo" or "go" or "winget" or "choco" or "scoop":
                return rest.Contains(" install ") || rest.Contains(" add ") || rest.Contains(" upgrade") || rest.Contains(" update")
                    || rest.Contains(" -s") || rest.Contains(" i ") ? Install : AsksFirst;
            case "rm" or "rmdir" or "del" or "erase" or "rd" or "remove-item" or "shred" or "unlink" or "mv" or "move-item" or "cp" or "dd" or "truncate" or "tee":
                return Delete;
            case "git":
                if (rest.StartsWith(" push", StringComparison.Ordinal))
                    return Send;
                return rest.StartsWith(" clean", StringComparison.Ordinal) || rest.StartsWith(" reset --hard", StringComparison.Ordinal)
                    || rest.StartsWith(" checkout --", StringComparison.Ordinal) ? Delete : AsksFirst;
            case "mail" or "sendmail" or "msmtp" or "mutt" or "swaks" or "scp" or "rsync" or "ssh" or "curl" or "wget"
                or "send-mailmessage" or "invoke-webrequest" or "invoke-restmethod":
                return Send;
            default:
                return AsksFirst;
        }
    }
}

/// <summary>
/// What the pet holds, from the runs the tray reads on its own status tick. The longest-waiting
/// approval is the one it shows; the rest queue behind it. An approval answered here is not shown
/// again while the run's file still says it waits (the daemon takes the answer a moment later), for
/// ten seconds at most. It owns no timer: the tick asks <see cref="Update"/>.
/// </summary>
public sealed class PetHeld
{
    /// <summary>How long an answer given on the pet hides its question while the file still shows it.</summary>
    public static readonly TimeSpan Settle = TimeSpan.FromSeconds(10);

    private readonly Dictionary<string, DateTime> _answered = new(StringComparer.Ordinal);
    private IReadOnlyList<PetApproval> _waiting = [];

    /// <summary>The approval the pet shows, or null when none waits.</summary>
    public PetApproval? Current => _waiting.Count > 0 ? _waiting[0] : null;

    /// <summary>How many wait behind the one shown.</summary>
    public int Behind => Math.Max(0, _waiting.Count - 1);

    /// <summary>The runs as the tray just read them.</summary>
    public void Update(IEnumerable<AgentRun> runs, DateTime now)
    {
        var all = PetApprovals.Waiting(runs);
        foreach (var key in _answered.Where(kv => now - kv.Value >= Settle || all.All(a => a.Key != kv.Key)).Select(kv => kv.Key).ToList())
            _answered.Remove(key);
        _waiting = all.Where(a => !_answered.ContainsKey(a.Key)).ToList();
    }

    /// <summary>
    /// Takes the right to answer this approval: true once. A second press, a second card or a second
    /// tick cannot send a second answer for the same question.
    /// </summary>
    public bool Claim(PetApproval approval, DateTime now)
    {
        if (!_answered.TryAdd(approval.Key, now))
            return false;
        _waiting = _waiting.Where(a => a.Key != approval.Key).ToList();
        return true;
    }

    /// <summary>The answer was refused (the run moved on): the question shows again if it is still there.</summary>
    public void Release(PetApproval approval) => _answered.Remove(approval.Key);
}
