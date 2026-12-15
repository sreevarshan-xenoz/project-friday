using System.Text.Json;
using System.Text.RegularExpressions;

namespace FridayTray.Core;

/// <summary>What <c>friday-ctl where --json</c> answered: the control and where it is (physical pixels), or why not.</summary>
public sealed record WhereResult(bool Found, string Name, string Reason, PhysicalRect? Bounds);

/// <summary>Why a ring goes away.</summary>
public enum RingEvent { Timeout, NewRing, PrivateMode, Panic, SwitchOff, ForegroundChanged }

/// <summary>What the tray knows when it asks whether a ring on the screen should stay.</summary>
public readonly record struct RingWatch(bool SwitchOn, bool Private, bool Panicked, long Foreground, long Baseline, bool ForegroundIsOurs);

/// <summary>
/// "Show me where" and "point at one control and ask" on Windows (switches <c>show-me</c> and
/// <c>point-ask</c>): which questions ask for a ring, how the daemon's answer is read, what the
/// label says, and what puts a ring away. The same words as <c>friday where</c> and the Linux ask
/// box. The ring itself, the host and the window are the tray's; nothing here touches the screen.
/// </summary>
public static partial class ShowMe
{
    public const string Feature = "show-me";

    /// <summary>The ring goes away by itself after this long.</summary>
    public const int RingMs = 6000;

    /// <summary>The longest a name or a reason is shown, in characters.</summary>
    public const int MaxName = 40, MaxReason = 90;

    public const string NotWhere = "FRIDAY found it but couldn't tell where it is on the screen.";
    public const string NoAnswer = "FRIDAY couldn't look for that just now (is FRIDAY running?).";

    /// <summary>"where's …", "where is …", "where are …", "where do I find …", "where can I find …" and "show me …": the Linux ask box's words.</summary>
    [GeneratedRegex(@"^\s*(where(['’]s|\s+is|\s+are|\s+do\s+i\s+find|\s+can\s+i\s+find)|show\s+me)\s+\S", RegexOptions.IgnoreCase)]
    private static partial Regex Lead();

    /// <summary>The question a ring answers, or null when this isn't one. The whole question goes to the daemon, as on Linux (it knows the lead-in words).</summary>
    public static string? Query(string? question)
    {
        if (string.IsNullOrWhiteSpace(question) || !Lead().IsMatch(question))
            return null;
        var q = question.Trim();
        return q.Length > 200 ? q[..200] : q;
    }

    /// <summary>What <c>friday-ctl where --json</c> printed (it mixes JSON with plain lines): the control and its place, or the reason in plain words.</summary>
    public static WhereResult ParseWhere(string output)
    {
        var o = Asking.JsonObjects(output ?? "").LastOrDefault(e => e.ValueKind == JsonValueKind.Object && e.TryGetProperty("found", out _));
        if (o.ValueKind != JsonValueKind.Object)
            return new WhereResult(false, "", NoAnswer, null);
        var found = o.GetProperty("found").ValueKind == JsonValueKind.True;
        var reason = Text(o, "reason");
        if (!found)
            return new WhereResult(false, "", reason.Length > 0 ? reason : "FRIDAY couldn't find that.", null);
        var bounds = o.TryGetProperty("bounds", out var b) ? Rect(b) : null;
        return bounds is null
            ? new WhereResult(false, "", NotWhere, null)
            : new WhereResult(true, Text(o, "name"), reason, bounds);
    }

    /// <summary>
    /// A miss that is no refusal (nothing by that name, an app that shows no controls) is not shown on its own:
    /// the question goes on and is answered in words, as on Linux. Everything else (a private window, panic,
    /// private mode with no local model, a switch off) is said and stops there.
    /// </summary>
    public static bool FallsThrough(string reason) =>
        reason.StartsWith("Couldn't find \"", StringComparison.Ordinal)
        || reason.Contains("can't see controls inside", StringComparison.Ordinal);

    /// <summary>The place a daemon <c>anchor</c> object gives (physical pixels), or null when it has none or it is empty.</summary>
    public static PhysicalRect? Rect(JsonElement e)
    {
        if (e.ValueKind != JsonValueKind.Object)
            return null;
        int? Int(string name) => e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetInt32(out var i) ? i : null;
        if (Int("x") is not { } x || Int("y") is not { } y || Int("width") is not { } w || Int("height") is not { } h || w <= 0 || h <= 0)
            return null;
        return new PhysicalRect(x, y, w, h);
    }

    /// <summary>The place a point ask's receipt line carries (<c>{"receipt": "...", "anchor": {...}}</c>), or null.</summary>
    public static PhysicalRect? AnchorLine(string line)
    {
        if (!line.StartsWith("{\"receipt\"", StringComparison.Ordinal))
            return null;
        try
        {
            using var doc = JsonDocument.Parse(line);
            return doc.RootElement.TryGetProperty("anchor", out var a) ? Rect(a) : null;
        }
        catch (JsonException)
        {
            return null;
        }
    }

    /// <summary>The place the finished answer's own result carries, for a receipt that was missed.</summary>
    public static PhysicalRect? AnchorIn(string output)
    {
        var last = Asking.JsonObjects(output ?? "").LastOrDefault(o => o.ValueKind == JsonValueKind.Object && !o.TryGetProperty("partial", out _) && !o.TryGetProperty("receipt", out _));
        return last.ValueKind == JsonValueKind.Object && last.TryGetProperty("anchor", out var a) ? Rect(a) : null;
    }

    private static string Text(JsonElement o, string name) =>
        o.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";

    // ---- the label ----

    /// <summary>
    /// The label beside the ring: "Here: Save" and the one line saying why. Whitespace is squeezed and
    /// each part is cut with an ellipsis; an empty name is "Here" and an empty reason is no second line.
    /// </summary>
    public static (string Title, string? Reason) Label(string? name, string? reason)
    {
        var n = Cut(name, MaxName);
        var r = Cut(reason, MaxReason);
        return (n.Length > 0 ? "Here: " + n : "Here", r.Length > 0 ? r : null);
    }

    private static string Cut(string? text, int max)
    {
        var t = string.Join(' ', (text ?? "").Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries));
        return t.Length <= max ? t : t[..(max - 1)].TrimEnd() + "…";
    }

    // ---- what puts a ring away ----

    /// <summary>May a ring be drawn now: the switch is on, and neither private mode nor panic is.</summary>
    public static bool CanShow(bool switchOn, bool isPrivate, bool panicked) => switchOn && !isPrivate && !panicked;

    /// <summary>
    /// What, if anything, puts the ring that is up away: panic first, then private mode, the switch, and
    /// another program's window taking the front (not FRIDAY's own: the answer card opens there while the
    /// ring still points at the control). Checked on the tray's own two-second tick; there is no timer here.
    /// </summary>
    public static RingEvent? Due(RingWatch w)
    {
        if (w.Panicked)
            return RingEvent.Panic;
        if (w.Private)
            return RingEvent.PrivateMode;
        if (!w.SwitchOn)
            return RingEvent.SwitchOff;
        if (w.Foreground != 0 && w.Foreground != w.Baseline && !w.ForegroundIsOurs)
            return RingEvent.ForegroundChanged;
        return null;
    }
}

/// <summary>Whether a ring is up and which window was in front when it was drawn; <see cref="ShowMe.Due"/> says what hides it.</summary>
public sealed class RingLife
{
    public bool Shown { get; private set; }
    public long Baseline { get; private set; }

    /// <summary>A ring is about to be drawn: false when it may not be (nothing is then shown). A ring already up is replaced (<see cref="RingEvent.NewRing"/>).</summary>
    public bool Show(bool switchOn, bool isPrivate, bool panicked, long foreground)
    {
        if (!ShowMe.CanShow(switchOn, isPrivate, panicked))
        {
            Shown = false;
            return false;
        }
        Shown = true;
        Baseline = foreground;
        return true;
    }

    /// <summary>The ring was put away (whatever the reason); false when none was up.</summary>
    public bool End()
    {
        var was = Shown;
        Shown = false;
        return was;
    }

    /// <summary>What hides the ring now, if anything (null when none is up or nothing does).</summary>
    public RingEvent? Check(RingWatch w) => Shown ? ShowMe.Due(w with { Baseline = Baseline }) : null;
}
