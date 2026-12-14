namespace FridayTray.Core;

/// <summary>How the pet answers a poke: nothing visible (the engine only counts it), a small bob, or a flinch.</summary>
public enum PetPokeReaction { None, Bob, Flinch }

/// <summary>
/// Poking the desktop pet (no switch of its own, as on Linux: it is the life engine's touch, so it needs
/// <c>pet-living</c> here and <c>pet-life</c>). A right click on the pet, or the ring's Poke line, tells the
/// engine <c>friday-ctl pet touch poke</c>: it counts the poke, a pile of them sours its mood and past the fourth
/// it answers <c>flinch</c>. A sleeping pet wakes (with its stretch). The pet answers once per poke: a small
/// sideways shake for a flinch (FRIDAY Shell's three 50 ms steps of 6 px), a small bob otherwise; both are one
/// short animation that plays only then. No cooldown of its own: a poke while the engine is still answering the
/// last one is dropped. Inert in private mode (not even its pose), after panic, hidden, while a card or the typed
/// box is open, while it listens or is dragged, and while it holds an approval. The rules here are the parts
/// that are not UI.
/// </summary>
public static class PetPoke
{
    /// <summary>What the engine is told (FRIDAY Shell runs the same two words).</summary>
    public static readonly string[] Args = ["touch", "poke"];

    /// <summary>The ring's Poke line, with the command it stands for (Linux's wording).</summary>
    public const string Id = "poke", Label = "Poke", Hint = "friday-ctl pet touch poke";

    /// <summary>The flinch: three steps of 50 ms, 6 px to the left, 6 px to the right, home (FRIDAY Shell's).</summary>
    public const double FlinchPx = 6, StepMs = 50;

    /// <summary>A right click within this long of a card closing is the click that closed it (a click away), not a poke.</summary>
    public static readonly TimeSpan AfterCard = TimeSpan.FromMilliseconds(500);

    /// <summary>The bob: how far up, and how long each way.</summary>
    public const double BobPx = 4, BobMs = 70;

    /// <summary>May a poke be taken now? Needs the living pet (the engine) and a calm, visible, non-private pet.</summary>
    public static bool Allowed(bool livingOn, PetSurroundings s, bool privatePose, bool cardOpen, bool listening, bool dragging) =>
        livingOn && DesktopPet.Visible(s) && !privatePose && !cardOpen && !listening && !dragging;

    /// <summary>The engine's answer to the poke: <c>flinch</c> is a flinch, anything else a bob.</summary>
    public static PetPokeReaction React(string react, bool motion) =>
        !motion ? PetPokeReaction.None : react == "flinch" ? PetPokeReaction.Flinch : PetPokeReaction.Bob;
}
