using System.Text.Json;

namespace FridayTray.Core;

/// <summary>One pet of the family as the den shows it (<c>friday-ctl pet den</c>): who, whether it is still an egg (put aside, and whether it may still be turned), whether it is the one out, and its stones.</summary>
public sealed record PetDenEntry(string Species, bool Egg, bool Active, bool Dormant, bool CanTurn, int Stones);

/// <summary>The three quiet choices for an egg, as <c>friday-ctl pet egg</c> names them.</summary>
public enum PetEggAct { Later, Out, Turn }

/// <summary>
/// Eggs, hatching and the den on Windows (switches <c>pet-life</c>, which the engine needs, and <c>pet-eggs</c>, which only
/// lets the engine gift a new egg; the same names and defaults as on Linux). The family itself (who is an egg, who is out,
/// when an egg hatches) is the engine's, <c>friday-ctl pet</c>: the tray only asks and draws. This file holds the parts that
/// are not UI: which pet is shown, the egg's warmth, the first word a hatchling says, the den's list and the commands it
/// builds. It has no timer: the tray's own two-second status check and the pet window's one animation do the rest.
/// </summary>
public static class PetFamily
{
    public const string EggsSwitch = "pet-eggs";

    /// <summary>A family is at most six pets (the engine has six species and no two are alike).</summary>
    public const int Max = 6;

    /// <summary>An egg takes three days to hatch (the engine's HATCH_SECS); the shell warms its edge as that nears.</summary>
    public const double HatchSeconds = 3 * 86400;

    /// <summary>The ceremony: the egg rocks (three 90 ms steps of 5 degrees, FRIDAY Shell's eggSway), then holds still until 2.5 s have passed since the answer (Shell's hatchBeat).</summary>
    public const int RockStepMs = 90, HoldMs = 2500;
    public const double RockDegrees = 5;

    /// <summary>Cookie was called Mote before 2026-12-03; an old name in the engine's files means Cookie.</summary>
    public static string Canon(string species) => species == "mote" ? PetChoice.Cookie : species;

    /// <summary>The engine's own switch for another egg as a gift: on unless it is in the off list (Linux's default).</summary>
    public static bool EggsOn(IReadOnlyDictionary<string, string> env) =>
        AppSettings.FeatureOn(env, EggsSwitch) && AppSettings.FeatureOn(env, PetLiving.LifeSwitch);

    /// <summary>
    /// Which pet is shown: Settings' pick, unless the engine's family has an active pet and the engine is on
    /// (pet-living and pet-life, <see cref="PetLiving.IsOn"/>), which then wins as it does on Linux (FRIDAY Shell:
    /// <c>lives &amp;&amp; lifeSpecies !== "" ? lifeSpecies : Config.pet</c>). Off in Settings hides the pet whatever the engine says;
    /// a pet nobody knows (the engine never says one) is the pick.
    /// </summary>
    public static string Species(string pick, PetLifeAnswer? engine, bool engineOn) =>
        pick == PetChoice.Off ? PetChoice.Off
        : engineOn && engine is { Off: false } && PetChoice.Pets.Contains(engine.Active) ? engine.Active
        : pick;

    /// <summary>How warm the egg's edge is, 0 to 0.7 (white): nothing three days out, 0.7 at the end (FRIDAY Shell: <c>1 - (hatchAt - now) / 259200</c>, kept in 0 to 0.7).</summary>
    public static double Warmth(double hatchAt, double nowUnix) => Math.Clamp(1 - (hatchAt - nowUnix) / HatchSeconds, 0, 0.7);

    /// <summary>The hatchling's first word, FRIDAY Shell's table (<c>debut</c>); any other pet says "hello.".</summary>
    public static string Debut(string species) => species switch
    {
        "cookie" => "…oh. hello.",
        "ferro" => "online.",
        "iris" => "so bright!",
        "bolt" => "ready!",
        "kiri" => "mm. hi.",
        "nox" => "…too bright.",
        _ => "hello.",
    };

    /// <summary>
    /// The first word as a bubble, or null: never when <c>pet-speech</c> is off (the bubble is the pet speaking) and never when the
    /// quiet rules say no bubble may show now (<see cref="PetSpeech.May"/>); then it is dropped, not kept for later.
    /// </summary>
    public static string? DebutLine(string species, bool speechOn, bool may) => speechOn && may ? Debut(species) : null;

    /// <summary>The den's rows: the engine's order, at most six, each a species this tray can draw (anything else is left out).</summary>
    public static IReadOnlyList<PetDenEntry> ParseDen(string? text)
    {
        try
        {
            var line = (text ?? "").Split('\n').Select(l => l.Trim()).LastOrDefault(l => l.StartsWith('[')) ?? "";
            using var doc = JsonDocument.Parse(line);
            if (doc.RootElement.ValueKind != JsonValueKind.Array)
                return [];
            var rows = new List<PetDenEntry>();
            foreach (var m in doc.RootElement.EnumerateArray())
            {
                if (m.ValueKind != JsonValueKind.Object)
                    continue;
                var species = Canon(Str(m, "species"));
                if (!PetChoice.Pets.Contains(species) || rows.Any(r => r.Species == species))
                    continue;
                rows.Add(new PetDenEntry(species, Flag(m, "egg"), Flag(m, "active"), Flag(m, "dormant"), Flag(m, "can_turn"), (int)Math.Clamp(Num(m, "stones"), 0, 99)));
                if (rows.Count == Max)
                    break;
            }
            return rows;
        }
        catch (JsonException)
        {
            return [];
        }
    }

    private static string Str(JsonElement e, string name) => e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";

    private static bool Flag(JsonElement e, string name) => e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.True;

    private static double Num(JsonElement e, string name) => e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetDouble(out var d) ? d : 0;

    /// <summary>The words under a pet: "egg", or its name with a dot when it is the one out.</summary>
    public static string Caption(PetDenEntry e) => e.Egg ? "egg" : e.Species + (e.Active ? " •" : "");

    /// <summary>The small line under a hatched pet: its stones, FRIDAY Shell's "N stones".</summary>
    public static string Stones(PetDenEntry e) => e.Stones + " stones";

    /// <summary>The line of an egg's first button: "take out" for one put aside, else "later".</summary>
    public static string LaterLabel(PetDenEntry e) => e.Dormant ? "take out" : "later";

    /// <summary>Can this one be brought out? A hatched pet that is not already out (an egg cannot).</summary>
    public static bool CanSwitch(PetDenEntry e) => !e.Egg && !e.Active;

    /// <summary>The command that brings a hatched pet out: <c>friday-ctl pet switch &lt;species&gt;</c>.</summary>
    public static string[] SwitchArgs(string species) => ["pet", "switch", species];

    /// <summary>The command for an egg: <c>pet egg later|out &lt;species&gt;</c> (a put-aside egg's "out"), or <c>pet egg turn &lt;species&gt;</c>.</summary>
    public static string[] EggArgs(PetEggAct act, string species) => ["pet", "egg", act switch { PetEggAct.Out => "out", PetEggAct.Turn => "turn", _ => "later" }, species];

    /// <summary>The act for the first button of an egg: put aside, or take out when it already is.</summary>
    public static PetEggAct Act(PetDenEntry e) => e.Dormant ? PetEggAct.Out : PetEggAct.Later;
}

/// <summary>
/// Notices a hatching, once. The engine says <c>"hatched": "iris"</c> in the one answer where it hatched the egg that is the
/// active pet (FRIDAY Shell plays the ceremony then); an egg seen earlier that is the same pet and no longer an egg is a
/// hatching too, when its answer came by another way. A pet that was already hatched when the tray first asked is no hatching,
/// and neither is a second answer about the same pet.
/// </summary>
public sealed class PetHatching
{
    private string _eggOf = "";

    /// <summary>Forget what was seen (the engine went off or the pet changed): the next answer starts afresh.</summary>
    public void Forget() => _eggOf = "";

    /// <summary>The species that hatched in <paramref name="answer"/>, or null.</summary>
    public string? Observe(PetLifeAnswer answer)
    {
        var was = _eggOf;
        _eggOf = answer.Off || !answer.Egg ? "" : answer.Active;
        if (answer.Off || answer.Active == "")
            return null;
        if (answer.Hatched == answer.Active && !answer.Egg)
            return answer.Active;
        return was == answer.Active && !answer.Egg ? answer.Active : null;
    }
}
