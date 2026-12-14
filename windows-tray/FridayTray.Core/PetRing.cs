using System.Text.RegularExpressions;

namespace FridayTray.Core;

/// <summary>One line of the pet's right-click ring: what it does, and where else the same thing is.</summary>
public sealed record PetRingItem(string Id, string Label, string Hint);

/// <summary>What the failure mark needs from state.json and the surroundings, once per status tick.</summary>
public readonly record struct PetFailInput(bool SwitchOn, bool Present, bool Working, bool Private, double CompletedMs, string Outcome);

/// <summary>
/// The desktop pet's failure mark, why card and right-click ring (switch:
/// <c>pet-ring</c>, opt-in, the same name and default as on Linux). After an
/// ask or goal fails, the pet holds a small "!" until it is clicked; the
/// card says why in plain words (what <c>friday-ctl fix-it</c> prints) and
/// offers Retry and Close. A right click opens the ring. The rules here are
/// the parts that are not UI; the wording is FRIDAY Shell's.
/// </summary>
public static class PetRing
{
    public const string SwitchName = "pet-ring";

    public const string CardHeading = "That didn't finish";
    public const string MarkName = "That didn't finish. Click to see why";
    public const string NoReason = "That didn't finish, and there is nothing more to say about why. Try again.";

    public const string Screen = "screen", Selection = "selection", Hide = "hide", TurnOff = "off";

    /// <summary>The questions the ring's two ask lines start with (the ask box opens with them filled in; Send is the usual consent).</summary>
    public const string ScreenQuestion = "What is on my screen, in short?";
    public const string SelectionQuestion = "Summarise this in a few sentences.";

    public static string FlagFile(Paths p) => Path.Combine(p.ConfigDir, SwitchName);

    /// <summary>Off until its flag file exists, and off whenever the switch is in the off list.</summary>
    public static bool IsOn(IReadOnlyDictionary<string, string> env, bool flagExists) =>
        flagExists && AppSettings.FeatureOn(env, SwitchName);

    /// <summary>
    /// A failure is an outcome that says fail, error or abort; a cancel is not one
    /// (state.json last_goal.outcome: completed, failed, cancelled, paused, recoverable).
    /// </summary>
    public static bool Failed(string? outcome) =>
        outcome is { Length: > 0 }
        && Regex.IsMatch(outcome, "fail|error|abort", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)
        && !outcome.Contains("cancel", StringComparison.OrdinalIgnoreCase);

    /// <summary>
    /// The card's text: only FRIDAY's own "What went wrong" lines (a cause and the one step),
    /// never a raw model or provider error or anything else the command printed.
    /// </summary>
    public static string WhyText(string? ctlOutput)
    {
        var t = (ctlOutput ?? "").Trim();
        return t.StartsWith("What went wrong", StringComparison.Ordinal) ? t : NoReason;
    }

    /// <summary>The question part of a goal (what Retry asks again): the text before any attached context.</summary>
    public static string Question(string? goal)
    {
        var g = goal ?? "";
        var end = g.Length;
        foreach (var m in new[] { "\n\n[", "\n\nUse this text as context:", "\r\n\r\n[", "\r\n\r\nUse this text as context:" })
        {
            var i = g.IndexOf(m, StringComparison.Ordinal);
            if (i >= 0 && i < end)
                end = i;
        }
        return g[..end].Trim();
    }

    /// <summary>
    /// The lines of the right-click menu. With the switch off it is the first slice's two lines
    /// (no hints); with it on, the ring: the two asks Windows has, then the same two lines. Drop,
    /// held approvals, bubble, Private and Panic are not here: Windows has none of them yet. With
    /// <paramref name="pokeOn"/> (the living pet) the ring ends with Poke, Linux's last line.
    /// </summary>
    public static IReadOnlyList<PetRingItem> Items(bool ringOn, string? screenKey = null, string? selectionKey = null, bool pokeOn = false)
    {
        PetRingItem hide = new(Hide, "Hide for an hour", ringOn ? "Back in an hour" : "");
        PetRingItem off = new(TurnOff, "Turn the pet off", ringOn ? "Settings turns it back on" : "");
        if (!ringOn)
            return [hide, off];
        List<PetRingItem> items =
        [
            new(Screen, "What's on screen", screenKey ?? "Tray menu: Ask about the screen"),
            new(Selection, "Summarise selection", selectionKey ?? "Tray menu: Ask about selection"),
            hide,
            off,
        ];
        if (pokeOn)
            items.Add(new(PetPoke.Id, PetPoke.Label, PetPoke.Hint));
        return items;
    }
}

/// <summary>
/// Whether the pet holds the failure mark. It follows state.json's last goal: a new ask clears
/// it, one that ends sets it when it failed (not a cancel) and clears it when it did not; told
/// apart by when it ended, so a failure from before the tray started (or before the switch was
/// turned on) is not news. Private mode and turning the switch off clear it. Close clears it;
/// Esc or a click away from the card leaves it.
/// </summary>
public sealed class PetFailMark
{
    private double _seen = -1;

    public bool Marked { get; private set; }

    public void Update(PetFailInput s)
    {
        if (!s.SwitchOn)
        {
            Marked = false;
            _seen = -1;
            return;
        }
        if (s.Private || s.Working)
            Marked = false;
        // No readable state (the daemon is writing it, or it is not running): nothing changed.
        if (!s.Present)
            return;
        if (_seen < 0)
        {
            // The first look only notes when the last goal ended.
            _seen = s.CompletedMs;
            return;
        }
        // Judged when it ends, not while it runs.
        if (s.Working || s.CompletedMs == _seen)
            return;
        _seen = s.CompletedMs;
        Marked = !s.Private && PetRing.Failed(s.Outcome);
    }

    /// <summary>Close on the card (or Retry): the mark is cleared.</summary>
    public void Dismiss() => Marked = false;
}
