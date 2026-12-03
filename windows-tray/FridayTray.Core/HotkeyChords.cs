namespace FridayTray.Core;

/// <summary>A hotkey: Win/Ctrl/Alt/Shift (the RegisterHotKey flags) and one letter or digit.</summary>
public readonly record struct Chord(uint Mods, char Key)
{
    public string Label => HotkeyChords.Format(this);
}

/// <summary>
/// The chords behind the three ask hotkeys: parsing, checking, the order to
/// try them in, and keeping the person's pick in friday.env
/// (FRIDAY_HOTKEY_ASK / _SELECTION / _SCREEN, e.g. "Ctrl+Alt+K").
/// Only the chord is configurable, never what an action does.
/// </summary>
public static class HotkeyChords
{
    public const uint Alt = 0x1, Ctrl = 0x2, Shift = 0x4, Win = 0x8;
    public const string Feature = "hotkey-recovery";

    public static string EnvName(AskKind kind) => kind switch
    {
        AskKind.Plain => "FRIDAY_HOTKEY_ASK",
        AskKind.Selection => "FRIDAY_HOTKEY_SELECTION",
        _ => "FRIDAY_HOTKEY_SCREEN",
    };

    public static Chord Default(AskKind kind) => kind switch
    {
        AskKind.Plain => new(Win, 'Y'),
        AskKind.Selection => new(Win | Alt, 'Y'),
        _ => new(Win | Ctrl, 'Y'),
    };

    public static Chord Fallback(AskKind kind) => kind switch
    {
        AskKind.Plain => new(Ctrl | Alt, 'Y'),
        AskKind.Selection => new(Ctrl | Alt | Shift, 'Y'),
        _ => new(Ctrl | Alt | Shift, 'S'),
    };

    /// <summary>A modifier other than Shift (Shift+Y would break typing) and a letter or digit.</summary>
    public static bool Valid(Chord c) =>
        (c.Mods & (Win | Ctrl | Alt)) != 0 && (c.Mods & ~(Win | Ctrl | Alt | Shift)) == 0
        && (c.Key is >= 'A' and <= 'Z' or >= '0' and <= '9');

    /// <summary>"Win+Alt+Y" in any order and case; false if it isn't a valid chord.</summary>
    public static bool TryParse(string? text, out Chord chord)
    {
        chord = default;
        if (string.IsNullOrWhiteSpace(text))
            return false;
        uint mods = 0;
        char key = '\0';
        foreach (var part in text.Split('+', StringSplitOptions.TrimEntries))
        {
            switch (part.ToLowerInvariant())
            {
                case "win": mods |= Win; break;
                case "ctrl": mods |= Ctrl; break;
                case "alt": mods |= Alt; break;
                case "shift": mods |= Shift; break;
                default:
                    if (part.Length != 1 || key != '\0')
                        return false;
                    key = char.ToUpperInvariant(part[0]);
                    break;
            }
        }
        var parsed = new Chord(mods, key);
        if (!Valid(parsed))
            return false;
        chord = parsed;
        return true;
    }

    public static string Format(Chord c)
    {
        var parts = new List<string>();
        if ((c.Mods & Win) != 0) parts.Add("Win");
        if ((c.Mods & Ctrl) != 0) parts.Add("Ctrl");
        if ((c.Mods & Alt) != 0) parts.Add("Alt");
        if ((c.Mods & Shift) != 0) parts.Add("Shift");
        parts.Add(c.Key.ToString());
        return string.Join('+', parts);
    }

    /// <summary>The chord the person picked for <paramref name="kind"/>, if it is saved, valid and the switch is on.</summary>
    public static Chord? Chosen(IReadOnlyDictionary<string, string> env, AskKind kind) =>
        AppSettings.FeatureOn(env, Feature) && env.TryGetValue(EnvName(kind), out var v) && TryParse(v, out var c) ? c : null;

    /// <summary>What FRIDAY wants for <paramref name="kind"/>: the pick, or the Windows-key default.</summary>
    public static Chord Wanted(IReadOnlyDictionary<string, string> env, AskKind kind) => Chosen(env, kind) ?? Default(kind);

    /// <summary>Chords to try in order: the pick, the default, then the Ctrl+Alt fallback, each once.</summary>
    public static IReadOnlyList<Chord> Choices(IReadOnlyDictionary<string, string> env, AskKind kind)
    {
        var list = new List<Chord>();
        foreach (var c in new[] { Chosen(env, kind) ?? Default(kind), Default(kind), Fallback(kind) })
            if (!list.Contains(c))
                list.Add(c);
        return list;
    }

    /// <summary>friday.env text with the pick saved; unchanged when the chord isn't valid.</summary>
    public static string WithChord(string existing, AskKind kind, Chord chord) =>
        Valid(chord) ? EnvFile.WithSetting(existing, EnvName(kind), Format(chord)) : existing;

    /// <summary>Kinds whose wanted chord is not the one registered (taken, or fell back), for the notice.</summary>
    public static IReadOnlyList<(AskKind Kind, string Wanted)> Taken(
        IReadOnlyDictionary<string, string> env, IReadOnlyDictionary<AskKind, string> registered)
    {
        var taken = new List<(AskKind, string)>();
        foreach (var kind in new[] { AskKind.Plain, AskKind.Selection, AskKind.Screen })
        {
            var want = Format(Wanted(env, kind));
            if (!registered.TryGetValue(kind, out var got) || got != want)
                taken.Add((kind, want));
        }
        return taken;
    }

    public static string TakenMessage(string wanted) => $"{wanted} is used by another program. Pick another key";
}
