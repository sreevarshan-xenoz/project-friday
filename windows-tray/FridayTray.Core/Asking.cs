using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace FridayTray.Core;

public enum AskKind { Plain, Selection, Screen }

/// <summary>
/// How a question is asked beyond its words: search the web first, or answer
/// again with more care from a model other than <see cref="Avoid"/> (the
/// "provider/model" that gave the answer being retried). <see cref="Spoken"/>:
/// asked by voice, so a confirmation can be answered by voice too.
/// <see cref="ConfirmId"/>: the id of the card the daemon issued for the action being
/// confirmed (a yes counts only with it); <see cref="ConfirmByAct"/>: the yes is this
/// app's own "Act, then tell me" answer, not a person's (the daemon never accepts that
/// for spending, sending as you, deleting or overwriting, or installing).
/// <see cref="PressMs"/>: when the ask's words were in hand, for the timings (see <see cref="PressStamp"/>); none for
/// an ask typed into a box, a screen ask, a standing task or a confirmation.
/// </summary>
public sealed record AskOptions(bool Web = false, bool Thorough = false, string? Avoid = null, string? Region = null, bool Spoken = false, bool Scheduled = false, string? ConfirmId = null, bool ConfirmByAct = false, long? PressMs = null);

/// <summary>A tool action pending explicit confirmation before execution.</summary>
public sealed record NeedsConfirmation(string Tool, string Action, string? Preview = null, string? ApprovalId = null);

/// <summary>Details of the provider and model that served the answer.</summary>
public sealed record ServedByInfo(string Provider, string Model, long Ms);

/// <summary>What the tray shows after an ask.</summary>
public sealed record AskOutcome(
    bool Ok,
    string Answer,
    string? Details,
    bool DaemonDown,
    NeedsConfirmation? Confirmation = null,
    ServedByInfo? ServedBy = null,
    int Masked = 0,
    IReadOnlyList<string>? Used = null,
    bool Local = false)
{
    public NeedsConfirmation? NeedsConfirmation => Confirmation;
}

/// <summary>
/// The ask flow of `friday ask` (packaging/linux/friday), minus the desktop:
/// build the request, the friday-ctl arguments, and turn friday-ctl's output
/// into an answer or a plain-language failure.
/// </summary>
public static partial class Asking
{
    public const int MaxContextChars = 12000;
    /// <summary>What the model reads where a text was cut, so it never takes a part for the whole.</summary>
    public const string Cut = "[… the rest was cut]";
    public const int MaxFileContextChars = 8000;

    /// <summary>The goal text sent to FRIDAY: the question, plus selected or file text as context.</summary>
    public static string BuildRequest(string question, string? context, int maxContextChars = MaxContextChars)
    {
        if (string.IsNullOrWhiteSpace(context))
            return question;
        // Never half of an emoji at the cut.
        var end = context.Length > maxContextChars && char.IsHighSurrogate(context[maxContextChars - 1]) ? maxContextChars - 1 : maxContextChars;
        var ctx = context.Length > maxContextChars ? context[..end] + "\n" + Cut : context;
        return $"{question}\n\nUse this text as context:\n\"\"\"\n{ctx}\n\"\"\"";
    }

    /// <summary>Whether a typed question is about FRIDAY itself (it names FRIDAY,
    /// a hotkey or a shortcut): then FRIDAY's guide goes with it, as on Linux.</summary>
    public static bool AboutFriday(string question) =>
        System.Text.RegularExpressions.Regex.Split(question.ToLowerInvariant(), "[^a-z0-9']+")
            .Any(w => w is "friday" or "friday's" or "hotkey" or "hotkeys" or "shortcut" or "shortcuts");

    /// <summary>The request with excerpts from FRIDAY's guide (friday-ctl docs), if any.</summary>
    public static string WithDocs(string request, string docs) =>
        string.IsNullOrWhiteSpace(docs)
            ? request
            : $"{request}\n\n[docs]\nThese excerpts from documentation on this computer may help. Use them only if they fit, and name the one you use (for example \"FRIDAY guide: The three keys\"):\n\"\"\"\n{docs.Trim()}\n\"\"\"";

    /// <summary>friday-ctl's arguments for this ask.</summary>
    public static string[] CtlArguments(AskKind kind, string question, string request) =>
        CtlArguments(kind, question, request, null);

    /// <summary>friday-ctl's arguments for this ask, optionally confirming an action.</summary>
    public static string[] CtlArguments(AskKind kind, string question, string request, string? confirm) =>
        CtlArguments(kind, question, request, confirm, null);

    /// <summary>friday-ctl's arguments for this ask, with its confirmation and options.</summary>
    public static string[] CtlArguments(AskKind kind, string question, string request, string? confirm, AskOptions? options)
    {
        // Pressing the key and typing the question is the per-use consent;
        // the daemon's ContextGate still enforces it.
        if (kind == AskKind.Screen)
        {
            var screen = new List<string> { "context", "screen", "--yes", "--ask", question, "--stream" };
            // An area the user dragged out: only that goes to the provider.
            if (!string.IsNullOrEmpty(options?.Region))
                screen.AddRange(["--region", options.Region]);
            return [.. screen];
        }
        var args = new List<string> { "goal", "--wait" };
        if (!string.IsNullOrEmpty(confirm))
        {
            args.AddRange(["--confirm", confirm]);
            // The card the yes answers: without its id the daemon asks again.
            if (!string.IsNullOrEmpty(options?.ConfirmId))
                args.AddRange(["--confirm-id", options.ConfirmId]);
            if (options?.ConfirmByAct == true)
                args.AddRange(["--confirm-by", "act"]);
        }
        if (options?.Web == true)
            args.Add("--web");
        // A standing task on its own: only what can be undone runs.
        if (options?.Scheduled == true)
            args.Add("--scheduled");
        if (options?.Thorough == true)
        {
            args.Add("--thorough");
            if (!string.IsNullOrEmpty(options.Avoid) && options.Avoid.Contains('/'))
                args.AddRange(["--avoid", options.Avoid]);
        }
        // The request (with any selection or page text) goes on stdin, not the
        // command line, which other programs can read.
        args.Add("-");
        return [.. args];
    }

    /// <summary>
    /// A question that starts with "search the web for", "search" or "look up"
    /// asks for a web search (and only then: FRIDAY never searches on its
    /// own). Returns the question without that prefix.
    /// </summary>
    public static (string Question, bool Web) WebQuestion(string question)
    {
        var m = WebPrefix().Match(question.Trim());
        if (!m.Success || string.IsNullOrWhiteSpace(m.Groups[1].Value))
            return (question, false);
        return (m.Groups[1].Value.Trim(), true);
    }

    [GeneratedRegex(@"^(?:search\s+the\s+web\s+for|search|look\s+up)\s+(.+)$", RegexOptions.IgnoreCase | RegexOptions.Singleline)]
    private static partial Regex WebPrefix();

    public const int MaxFollowUpContextChars = 6000;

    /// <summary>
    /// The request for a follow-up: the question, with the answer it follows. An answer that was
    /// made on this computer (a song riff named, say) is never put in the request: the question
    /// goes alone, so nothing of that answer reaches a model.
    /// </summary>
    public static string BuildFollowUp(string question, string previousAnswer, bool previousWasLocal = false)
    {
        if (previousWasLocal)
            return question;
        var prev = previousAnswer.Length > MaxFollowUpContextChars ? previousAnswer[..MaxFollowUpContextChars] : previousAnswer;
        return $"{question}\n\n[follow-up]\nThis follows up on my previous question and your answer:\n\"\"\"\n{prev}\n\"\"\"";
    }

    /// <summary>The "provider/model" to avoid when asking again, from who answered.</summary>
    public static string? AvoidFor(ServedByInfo? served) =>
        served is null || string.IsNullOrEmpty(served.Provider) ? null : $"{served.Provider}/{served.Model}";

    /// <summary>
    /// The answer so far while <paramref name="request"/> is the goal in flight:
    /// state.json's <c>current.partial</c>, which grows as the answer streams.
    /// Null when there is none yet, the goal is another one, or it has ended.
    /// </summary>
    public static string? PartialAnswer(string stateJson, string request)
    {
        try
        {
            using var doc = JsonDocument.Parse(stateJson);
            if (!doc.RootElement.TryGetProperty("current", out var cur) || cur.ValueKind != JsonValueKind.Object)
                return null;
            if (!cur.TryGetProperty("goal", out var goal) || goal.GetString() != request)
                return null;
            if (!cur.TryGetProperty("active", out var active) || active.ValueKind != JsonValueKind.True)
                return null;
            if (!cur.TryGetProperty("partial", out var partial) || partial.ValueKind != JsonValueKind.String)
                return null;
            var text = partial.GetString();
            return string.IsNullOrWhiteSpace(text) ? null : text;
        }
        catch (JsonException)
        {
            return null;
        }
    }

    /// <summary>
    /// What left for the model, from one line of <c>friday-ctl --stream</c>
    /// output (<c>{"receipt": "firefox · the window's text, 2.1k chars"}</c>),
    /// or null for any other line.
    /// </summary>
    public static string? ReceiptLine(string line)
    {
        if (!line.StartsWith("{\"receipt\"", StringComparison.Ordinal))
            return null;
        try
        {
            using var doc = JsonDocument.Parse(line);
            var text = doc.RootElement.GetProperty("receipt").GetString();
            return string.IsNullOrWhiteSpace(text) ? null : text;
        }
        catch (Exception e) when (e is JsonException or KeyNotFoundException or InvalidOperationException)
        {
            return null;
        }
    }

    /// <summary>
    /// What a selection ask sends besides the question, for the card before
    /// the first word: "your selection, 2.1k chars". Null for other asks.
    /// </summary>
    public static string? SelectionReceipt(AskKind kind, string? context)
    {
        if (kind != AskKind.Selection || string.IsNullOrEmpty(context))
            return null;
        var n = context.Length;
        var size = n < 1000 ? $"{n} chars" : $"{n / 1000.0:0.0}k chars";
        return $"your selection, {size}";
    }

    /// <summary>
    /// The answer so far from one line of <c>friday-ctl --stream</c> output
    /// (<c>{"partial": "..."}</c>), or null for any other line.
    /// </summary>
    public static string? PartialLine(string line)
    {
        if (!line.StartsWith("{\"partial\"", StringComparison.Ordinal))
            return null;
        try
        {
            using var doc = JsonDocument.Parse(line);
            var text = doc.RootElement.GetProperty("partial").GetString();
            return string.IsNullOrWhiteSpace(text) ? null : text;
        }
        catch (Exception e) when (e is JsonException or KeyNotFoundException or InvalidOperationException)
        {
            return null;
        }
    }

    /// <summary>
    /// Clipboard text that looks like a password or token (one long run of
    /// non-space characters mixing letters and digits) must not be sent to a
    /// cloud model by accident. A URL (…://…), a path (/…, ~/…, ./…, C:\…)
    /// or a dotted file name isn't one, unless one of its parts is such a run
    /// of 16 or more (a key in a URL, a JWT). Anything else with a slash
    /// (base64, an AWS secret) still is. Same rule as `friday_secret_shaped`
    /// on Linux (ASCII letters and digits, as there).
    /// </summary>
    public static bool LooksLikeSecret(string text)
    {
        static bool Mixed(string t) => t.Any(char.IsAsciiLetter) && t.Any(char.IsAsciiDigit);
        if (!TokenRun().IsMatch(text) || !Mixed(text))
            return false;
        if (!text.Contains("://") && !PathStart().IsMatch(text) && !DottedName().IsMatch(text))
            return true;
        return text.Split(['/', '\\', '.', ':', '?', '=', '&', '#']).Any(p => p.Length >= 16 && Mixed(p));
    }

    [GeneratedRegex(@"^\S{12,}$")]
    private static partial Regex TokenRun();

    [GeneratedRegex(@"^(/|~/|\./|\.\./|[A-Za-z]:[\\/])")]
    private static partial Regex PathStart();

    [GeneratedRegex(@"^[A-Za-z0-9_-]+(\.[A-Za-z0-9_-]+)+$")]
    private static partial Regex DottedName();

    /// <summary>
    /// Every top-level JSON object in friday-ctl's output, which mixes
    /// pretty-printed objects with plain log lines.
    /// </summary>
    public static List<JsonElement> JsonObjects(string output)
    {
        var found = new List<JsonElement>();
        var bytes = Encoding.UTF8.GetBytes(output);
        var i = 0;
        while (i < bytes.Length)
        {
            var start = Array.IndexOf(bytes, (byte)'{', i);
            if (start < 0)
                break;
            try
            {
                var reader = new Utf8JsonReader(bytes.AsSpan(start), new JsonReaderOptions { AllowTrailingCommas = true });
                using var doc = JsonDocument.ParseValue(ref reader);
                found.Add(doc.RootElement.Clone());
                i = start + (int)reader.BytesConsumed;
            }
            catch (JsonException)
            {
                i = start + 1;
            }
        }
        return found;
    }

    static string? Str(JsonElement o, string name) =>
        o.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() : null;

    /// <summary>
    /// Parse friday-ctl output into a pending confirmation if the goal failed because
    /// a gated tool requires explicit confirmation before executing.
    /// </summary>
    public static NeedsConfirmation? ParseConfirmation(string output)
    {
        var objects = JsonObjects(output);
        foreach (var o in objects.AsEnumerable().Reverse())
        {
            if (o.TryGetProperty("needs_confirmation", out var nc) && nc.ValueKind == JsonValueKind.Object)
            {
                var tool = Str(nc, "tool");
                var action = Str(nc, "action");
                var preview = Str(nc, "preview");
                var approvalId = Str(nc, "approval_id");
                if (!string.IsNullOrEmpty(tool) && !string.IsNullOrEmpty(action))
                    return new NeedsConfirmation(tool, action, preview, approvalId);
            }
        }
        return null;
    }

    /// <summary>
    /// Parse friday-ctl exit code and output into a pending confirmation.
    /// Exit code 3 is distinct from failure 1 and indicates a tool needs confirmation.
    /// </summary>
    public static NeedsConfirmation? ParseConfirmation(int exitCode, string output)
    {
        // Only the daemon's structured needs_confirmation counts, never text.
        return exitCode == 3 ? ParseConfirmation(output) : null;
    }

    private static string? ExtractRawError(AskKind kind, string output)
    {
        var objects = JsonObjects(output);
        if (kind == AskKind.Screen)
        {
            var last = objects.LastOrDefault(o => !o.TryGetProperty("partial", out _));
            return last.ValueKind == JsonValueKind.Object ? Str(last, "error") : null;
        }
        else
        {
            var last = objects.LastOrDefault(o => o.TryGetProperty("outcome", out _) || o.TryGetProperty("error", out _));
            return last.ValueKind == JsonValueKind.Object ? Str(last, "error") ?? Str(last, "outcome") : null;
        }
    }

    /// <summary>Turn friday-ctl's exit status and output into what the user sees.</summary>
    public static AskOutcome Interpret(AskKind kind, string question, bool exitOk, string output)
    {
        if (!exitOk && ParseConfirmation(output) is { } conf)
        {
            var rawErr = ExtractRawError(kind, output);
            return new AskOutcome(false, $"FRIDAY wants to run: {conf.Action}", rawErr, false, conf);
        }
        return InterpretCore(kind, question, exitOk, output);
    }

    /// <summary>Turn friday-ctl's exit code and output into what the user sees.</summary>
    public static AskOutcome Interpret(AskKind kind, string question, int exitCode, string output)
    {
        if (exitCode == 3 && ParseConfirmation(exitCode, output) is { } conf)
        {
            var rawErr = ExtractRawError(kind, output);
            return new AskOutcome(false, $"FRIDAY wants to run: {conf.Action}", rawErr, false, conf);
        }
        return InterpretCore(kind, question, exitCode == 0, output);
    }

    private static AskOutcome InterpretCore(AskKind kind, string question, bool exitOk, string output)
    {
        var objects = JsonObjects(output);
        string? result, error;
        ServedByInfo? servedBy = null;
        int masked = 0;
        var local = false;
        // What went into the answer besides the question: what the tray sent,
        // then what the daemon added (its "used" list).
        var used = new List<string>();
        if (kind == AskKind.Selection) used.Add("your selection");
        if (kind == AskKind.Screen)
        {
            // The result, not one of the {"partial": ...} lines before it.
            var last = objects.LastOrDefault(o => !o.TryGetProperty("partial", out _));
            result = last.ValueKind == JsonValueKind.Object ? Str(last, "response") : null;
            error = last.ValueKind == JsonValueKind.Object ? Str(last, "error") : null;
            // The daemon says what it sent (the window's text or a screenshot).
            if (last.ValueKind == JsonValueKind.Object && last.TryGetProperty("used", out var su) && su.ValueKind == JsonValueKind.Array)
                used.AddRange(su.EnumerateArray().Where(u => u.ValueKind == JsonValueKind.String).Select(u => u.GetString()!));
            else
                used.Add("the window in front");
        }
        else
        {
            var last = objects.LastOrDefault(o => o.TryGetProperty("outcome", out _));
            result = last.ValueKind == JsonValueKind.Object ? Str(last, "result") : null;
            error = last.ValueKind == JsonValueKind.Object ? Str(last, "error") ?? Str(last, "outcome") : null;
            if (last.ValueKind == JsonValueKind.Object)
            {
                if (last.TryGetProperty("masked", out var mk) && mk.TryGetInt32(out var mc))
                    masked = mc;
                local = last.TryGetProperty("local", out var lc) && lc.ValueKind == JsonValueKind.True;
                if (last.TryGetProperty("used", out var us) && us.ValueKind == JsonValueKind.Array)
                    used.AddRange(us.EnumerateArray()
                        .Where(u => u.ValueKind == JsonValueKind.String)
                        .Select(u => u.GetString()!));
                var sb = last.TryGetProperty("served_by", out var s) ? s : default;
                if (sb.ValueKind == JsonValueKind.Object)
                {
                    var provider = Str(sb, "provider");
                    var model = Str(sb, "model");
                    var ms = sb.TryGetProperty("ms", out var m) && m.TryGetInt64(out var v) ? v : 0;
                    if (!string.IsNullOrEmpty(provider))
                        servedBy = new ServedByInfo(provider, model ?? "", ms);
                }
            }
        }

        if (exitOk)
            return new AskOutcome(true, string.IsNullOrEmpty(result) ? $"Done: {question}" : result, null, false, Confirmation: null, ServedBy: servedBy, Masked: masked, Used: used, Local: local);

        var raw = string.IsNullOrEmpty(error) ? output.Trim() : error;
        var all = raw + output;
        if (all.Contains("FreeUsageLimitError"))
            return new AskOutcome(false, "OpenCode Zen's free limit is used up for now. Try again later, or add your own key (tray menu: AI provider).", raw, false, Masked: masked);
        // friday-ctl's own errors only: a provider's "connection refused"
        // (a local model server that isn't running) is not FRIDAY down.
        if (all.Contains("no token found") || all.Contains("cannot reach daemon"))
            return new AskOutcome(false, "FRIDAY isn't running, so I couldn't ask. Start it and try again.", raw, true, Masked: masked);
        if (all.Contains("timed out after"))
            return new AskOutcome(false, "This is taking longer than expected. FRIDAY may still be working on it: check the tray icon, or open the answers later.", raw, false, Masked: masked);
        return new AskOutcome(false, raw.Length > 0 ? raw : "FRIDAY couldn't answer that.", null, false, Masked: masked);
    }
}
