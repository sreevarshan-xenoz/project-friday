namespace FridayTray.Core;

/// <summary>
/// The ask history (questions only, newest first, no repeats, last 50) and
/// the answers on disk: the last one in last-answer.md, all of them appended
/// to answers.md. Same files and format as `friday ask` on Linux.
/// </summary>
public sealed class AnswerLog
{
    private readonly Paths _paths;
    private readonly Func<string, string?> _mask;

    /// <param name="mask">Masks keys and passwords in text that is kept
    /// (friday-ctl mask: the daemon's own rule); none: kept as it is. When it
    /// returns null (masking couldn't run), that text isn't kept at all.</param>
    public AnswerLog(Paths paths, Func<string, string?>? mask = null)
    {
        _paths = paths;
        _mask = mask ?? (s => s);
    }

    public IReadOnlyList<string> History() =>
        File.Exists(_paths.HistoryFile)
            ? File.ReadAllLines(_paths.HistoryFile).Where(l => l.Length > 0).ToList()
            : [];

    public void Remember(string question)
    {
        var masked = _mask(question);
        if (masked is null)
            return;
        question = masked;
        Directory.CreateDirectory(_paths.StateDir);
        var lines = new List<string> { question };
        lines.AddRange(History().Where(l => l != question));
        File.WriteAllLines(_paths.HistoryFile, lines.Take(50));
    }

    /// <summary>The line a local answer carries in its header, as <c>friday</c> on Linux writes it.</summary>
    public const string LocalMark = "_On this computer · nothing was sent_";

    /// <summary>Whether a saved answer says in its header (the first lines, not its own text) that it was made on this computer.</summary>
    public static bool IsLocal(string savedAnswer) =>
        savedAnswer.Split('\n').Take(8).Any(l => l.Trim() == LocalMark);

    public static string Render(string question, string? context, AskOutcome outcome, DateTime when, bool screen = false)
    {
        var sb = new System.Text.StringBuilder();
        sb.Append($"# {question}\n\n_{when:yyyy-MM-dd HH:mm}_\n\n");
        // Kept on this computer: the timeline never sends such an answer to a cloud model.
        if (outcome.Local)
            sb.Append(LocalMark).Append("\n\n");
        // That there was text, never the text itself (a selection can be
        // anything: a message, a password manager's page).
        if (!string.IsNullOrWhiteSpace(context))
            sb.Append("> (with the text you asked about; not kept)\n\n");
        // A screen ask's capture (window text or a screenshot) went once and
        // was never written anywhere (tests/e2e/ask.sh checks that on Linux).
        else if (screen)
            sb.Append("> (with what was on your screen, sent this once; not kept)\n\n");
        sb.Append(outcome.Answer).Append('\n');
        if (!string.IsNullOrEmpty(outcome.Details))
            sb.Append($"\n<details>\n\n```\n{outcome.Details}\n```\n");
        return sb.ToString();
    }

    public void Save(string question, string? context, AskOutcome outcome, DateTime when, bool screen = false)
    {
        Directory.CreateDirectory(_paths.StateDir);
        var text = _mask(Render(question, context, outcome, when, screen));
        if (text is null)
            return;
        File.WriteAllText(_paths.LastAnswerFile, text);
        File.AppendAllText(_paths.AnswersFile, SavedData.AnswerMarker + "\n" + text + "\n---\n\n");
    }
}
