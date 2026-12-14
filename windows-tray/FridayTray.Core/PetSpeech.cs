namespace FridayTray.Core;

/// <summary>
/// The desktop pet's speech bubbles (switch: <c>pet-speech</c>, the Linux switch with its default: on, and the
/// pet itself is opt-in; it needs <c>pet-life</c> too, which the engine does). The lines are not written here:
/// the life engine (<c>friday-ctl pet</c>) picks a line from a fixed pool by the pet's mood and bond and only
/// within its own budget (a few a day by temperament, Cookie three, and fewer after a bubble is dismissed), and
/// answers a stroke too; this file decides when a line may be shown. The agent lines ("claude is waiting for
/// you", "opencode is done") are <see cref="PetAgents"/>'s and need only pet-agents, as on Linux. One bubble at a
/// time, over the pet, never in private mode (not even in its pose), after panic, behind a full-screen app,
/// while locked, sent away, while a card or the typed box is open, while it listens or is dragged. The bubble
/// itself is a small window that takes no focus. The rules here are the parts that are not UI.
/// </summary>
public static class PetSpeech
{
    public const string SwitchName = "pet-speech";

    /// <summary>Longest line shown: words and characters (the engine's pool is at most 12 words; a longer line is not shown).</summary>
    public const int MaxWords = 12, MaxChars = 80;

    /// <summary>How long a bubble stays when the engine says nothing (FRIDAY Shell's default patience), and the range the engine's own (Cookie 6 s, Kiri 18 s) is kept in.</summary>
    public static readonly TimeSpan DefaultStay = TimeSpan.FromMilliseconds(7000), MinStay = TimeSpan.FromMilliseconds(3000), MaxStay = TimeSpan.FromMilliseconds(18000);

    /// <summary>The bubble's name for screen readers: the line itself.</summary>
    public const string DismissHint = "Click to dismiss; it will speak less";

    /// <summary>On unless it is in the off list (Linux's default); the engine needs pet-life too.</summary>
    public static bool IsOn(IReadOnlyDictionary<string, string> env) =>
        AppSettings.FeatureOn(env, SwitchName) && AppSettings.FeatureOn(env, PetLiving.LifeSwitch);

    /// <summary>A line as shown: one line of plain text, or null when there is none or it is too long to be a bubble.</summary>
    public static string? Clean(string? line)
    {
        var t = string.Join(' ', new string((line ?? "").Where(c => !char.IsControl(c)).ToArray()).Split(' ', StringSplitOptions.RemoveEmptyEntries));
        if (t.Length == 0 || t.Length > MaxChars || t.Split(' ').Length > MaxWords)
            return null;
        return t;
    }

    /// <summary>How long it stays: the engine's patience (ms) kept in its range, else the default.</summary>
    public static TimeSpan Stay(int persistMs) =>
        persistMs <= 0 ? DefaultStay : TimeSpan.FromMilliseconds(Math.Clamp(persistMs, (int)MinStay.TotalMilliseconds, (int)MaxStay.TotalMilliseconds));

    /// <summary>
    /// May a bubble be shown now? The pet on screen and not in private mode (not even its pose), no card or typed
    /// box open, not listening, not dragged, and not holding an approval (it has the envelope to show).
    /// </summary>
    public static bool May(PetSurroundings s, bool privatePose, bool cardOpen, bool listening, bool dragging) =>
        DesktopPet.Visible(s) && !privatePose && !cardOpen && !listening && !dragging;
}

/// <summary>
/// The one bubble: what it says and until when. A new line replaces the one showing (one at a time); a line
/// that may not be shown is dropped, never kept for later; it goes when its time is up or when it may not be
/// shown any more. Asked on the status tick and when an event brings a line: it owns no timer.
/// </summary>
public sealed class PetSpeaker
{
    public string? Text { get; private set; }

    public DateTime Until { get; private set; } = DateTime.MinValue;

    /// <summary>Is a bubble showing?</summary>
    public bool Showing => Text is not null;

    /// <summary>Says a line if it may be said. True when it is now showing.</summary>
    public bool Say(string? line, TimeSpan stay, bool may, DateTime now)
    {
        if (!may || PetSpeech.Clean(line) is not { } text)
            return false;
        Text = text;
        Until = now + stay;
        return true;
    }

    /// <summary>On the tick: the bubble goes when it may not be shown or its time is up. True when it just went.</summary>
    public bool Update(bool may, DateTime now)
    {
        if (Text is null || (may && now < Until))
            return false;
        Text = null;
        return true;
    }

    /// <summary>Dismissed by a click: gone. True when one was showing (the engine is then told, and speaks less).</summary>
    public bool Dismiss()
    {
        var was = Text is not null;
        Text = null;
        return was;
    }
}
