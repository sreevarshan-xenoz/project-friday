namespace FridayTray.Core;

/// <summary>
/// Which of FRIDAY's six characters the desktop pet is: Cookie (the default), Ferro, Iris, Bolt, Kiri or
/// Nox, or none. FRIDAY Shell keeps the pick in shell.json ("pet", `friday shell pet iris`, the Control
/// drawer's Desktop pet row); the Windows tray keeps it in the same file as its other looks, friday.env
/// (<c>FRIDAY_PET</c>, like <c>FRIDAY_PALETTE</c>), picked on Settings' Appearance page. Cookie is the
/// pick until another is chosen; a name nobody knows is Cookie (Shell's added pets, pet-packs, are not on
/// Windows). Only Cookie has the living sheets (pet-living), and the others have the three first: idle,
/// think and happy, 48 square frames of 160 px each. The picture files are FRIDAY Shell's own, byte for byte.
/// Eggs, hatching and the den (the engine's family, which can make another pet the active one) are a later slice.
/// </summary>
public static class PetChoice
{
    public const string EnvKey = "FRIDAY_PET";

    public const string Cookie = "cookie", Off = "off";

    /// <summary>FRIDAY's own pets, in Shell's order (Config.builtInPets).</summary>
    public static readonly string[] Pets = [Cookie, "ferro", "iris", "bolt", "kiri", "nox"];

    /// <summary>What Settings offers, in Shell's order: off, then the pets.</summary>
    public static IEnumerable<string> Choices => new[] { Off }.Concat(Pets);

    /// <summary>The pet picked in <paramref name="env"/>: a known name, <see cref="Off"/>, or Cookie (not set, an old name, or one that is not FRIDAY's).</summary>
    public static string Pick(IReadOnlyDictionary<string, string> env)
    {
        if (!env.TryGetValue(EnvKey, out var v))
            return Cookie;
        var name = v.Trim().ToLowerInvariant();
        return name == Off || Pets.Contains(name) ? name : Cookie;
    }

    /// <summary>The env file after picking <paramref name="pick"/>: Cookie is the default, so it is the line removed.</summary>
    public static string WithPick(string existing, string pick) =>
        EnvFile.WithSetting(existing, EnvKey, (pick == Off || Pets.Contains(pick)) && pick != Cookie ? pick : null);

    /// <summary>The name as Settings shows it: "Cookie", "Off".</summary>
    public static string Label(string pet) => pet.Length == 0 ? pet : char.ToUpperInvariant(pet[0]) + pet[1..];

    /// <summary>Is this one the living pet's? Only Cookie has the sheets for it.</summary>
    public static bool CanLive(string pet) => pet == Cookie;

    /// <summary>
    /// The frame of the idle sheet with the eyes shut, for the private pose: FRIDAY Shell's closedFrame
    /// ({ cookie: 20, ferro: 13, bolt: 8 }); the pets without one show the first frame.
    /// </summary>
    public static int ClosedFrame(string pet) => pet switch
    {
        Cookie => 20,
        "ferro" => 13,
        "bolt" => 8,
        _ => 0,
    };

    /// <summary>A sheet's address inside the exe (the pets' folders are embedded resources).</summary>
    public static string Resource(string pet, string sheet) => $"pack://application:,,,/friday-tray;component/Fluent/Pets/{pet}/{sheet}.png";
}
