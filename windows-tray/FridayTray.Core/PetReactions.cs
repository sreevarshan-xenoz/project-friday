namespace FridayTray.Core;

/// <summary>What the pet does when it notices the machine: a happy hop (the happy sheet, once) or a small stir (the idle sheet, once).</summary>
public enum PetReaction { None, Hop, Stir }

/// <summary>
/// The desktop pet notices the machine (switch: <c>pet-reactions</c>, on unless switched off, the Linux
/// default; the pet itself is opt-in, and it needs <c>pet-life</c> too, as on Linux): a happy hop when the
/// charger is plugged in, a small stir when it is unplugged or the network drops, and a happy hop when the
/// network comes back after a drop it saw (its own five minutes, see <see cref="PetReactor.TakeBack"/>). There is no
/// wording and never your content: only the machine's own facts. It reads Windows' own events (<c>SystemEvents.PowerModeChanged</c> and
/// <c>NetworkChange.NetworkAvailabilityChanged</c>, which the host listens to only while the pet is on screen),
/// never a poll. A reaction is the pet's own move, so it waits for any other to end: never while FRIDAY works
/// or a cheer plays, while a card or the typed box is open, while it listens or is dragged, while it holds an
/// approval, in private mode (not even its pose), after panic, behind a full-screen app, while locked or sent
/// away, with animations off (there would be nothing to see), or while it is an egg. And at most once in five minutes.
/// The rules here are the parts that are not UI.
/// </summary>
public static class PetReactions
{
    public const string SwitchName = "pet-reactions";

    /// <summary>At most one reaction in this long (FRIDAY Shell's 300000 ms).</summary>
    public static readonly TimeSpan Cooldown = TimeSpan.FromMinutes(5);

    /// <summary>On unless it is in the off list (Linux's default); needs pet-life too, which Linux's reactions need (<c>pet.lives</c>).</summary>
    public static bool IsOn(IReadOnlyDictionary<string, string> env) =>
        AppSettings.FeatureOn(env, SwitchName) && AppSettings.FeatureOn(env, PetLiving.LifeSwitch);

    /// <summary>
    /// The charger changed (<paramref name="before"/> and <paramref name="now"/> say whether the machine ran on its battery;
    /// null: not known, as on a desktop PC): unplugged is a stir, plugged in a hop; no change, or not known, nothing.
    /// </summary>
    public static PetReaction ForPower(bool? before, bool? now)
    {
        if (before is null || now is null || before == now)
            return PetReaction.None;
        return now == true ? PetReaction.Stir : PetReaction.Hop;
    }

    /// <summary>The network was reachable and is not now: a stir. Coming back, or no change, is nothing here (see <see cref="IsReturn"/>).</summary>
    public static PetReaction ForNetwork(bool before, bool now) => before && !now ? PetReaction.Stir : PetReaction.None;

    /// <summary>The network was not reachable and is now: the return, which has its own rules (<see cref="PetReactor.TakeBack"/>).</summary>
    public static bool IsReturn(bool before, bool now) => !before && now;

    /// <summary>The sheet a reaction plays, once: the happy one for a hop, the idle one for a stir.</summary>
    public static PetMove Move(PetReaction r) => r == PetReaction.Hop ? PetMove.Happy : PetMove.Idle;

    /// <summary>
    /// May the pet react now? Not while it is hidden or private (<see cref="DesktopPet.Visible(PetSurroundings)"/>),
    /// nor while a card or the typed box is open, it listens, it is dragged, it holds an approval or its pose is private,
    /// nor while another move plays (FRIDAY works, a cheer, a walk), nor as an egg, nor with animations off.
    /// </summary>
    public static bool May(PetSurroundings s, bool cardOpen, bool listening, bool dragging, bool holding, bool privatePose, bool busy, bool egg, bool motion) =>
        PetLiving.Calm(s, cardOpen, listening, dragging) && !holding && !privatePose && !busy && !egg && motion;
}

/// <summary>
/// The reactions' memory: when the pet last reacted (a reaction that was refused does not count), and, for the network's
/// return, whether a drop was seen and when the pet last hopped for a return (its own five minutes).
/// </summary>
public sealed class PetReactor
{
    /// <summary>A return this soon after the drop is a flapping link, not news.</summary>
    public static readonly TimeSpan Flap = TimeSpan.FromSeconds(3);

    private DateTime _last = DateTime.MinValue;
    private DateTime _lastBack = DateTime.MinValue;
    private DateTime? _droppedAt;

    /// <summary>The network dropped (seen by the pet, whether or not it could react to it).</summary>
    public void Dropped(DateTime now) => _droppedAt = now;

    /// <summary>The pet starts listening: no earlier drop is remembered, so starting online (or a drop it never saw) is no return.</summary>
    public void Forget() => _droppedAt = null;

    /// <summary>
    /// The network came back: a hop, only when a drop was seen earlier, more than <see cref="Flap"/> ago, the switch is on, the pet
    /// may and five minutes have passed since the last return's hop (its own stamp: a drop's stir does not use it up). True when it is
    /// to be shown; that clears the remembered drop. A refused return is dropped, not kept, and uses up nothing.
    /// </summary>
    public bool TakeBack(bool switchOn, bool may, DateTime now)
    {
        if (_droppedAt is not { } dropped || now - dropped < Flap || !switchOn || !may || now - _lastBack < PetReactions.Cooldown)
            return false;
        _lastBack = now;
        _droppedAt = null;
        return true;
    }

    /// <summary>Takes the reaction when the switch is on, the pet may (<paramref name="may"/>) and the cooldown is over; true when it is to be shown.</summary>
    public bool Take(PetReaction reaction, bool switchOn, bool may, DateTime now)
    {
        if (reaction == PetReaction.None || !switchOn || !may || now - _last < PetReactions.Cooldown)
            return false;
        _last = now;
        return true;
    }
}
