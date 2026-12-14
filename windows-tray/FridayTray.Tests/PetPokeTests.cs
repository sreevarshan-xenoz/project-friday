using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PetPokeTests
{
    private static readonly PetSurroundings Clear = new(SwitchOn: true, Private: false, Panicked: false, FullScreen: false, Locked: false, Quiet: false);

    [Fact]
    public void A_poke_is_the_engines_touch_poke_as_on_Linux()
    {
        Assert.Equal(["touch", "poke"], PetPoke.Args);
        Assert.Equal(("poke", "Poke", "friday-ctl pet touch poke"), (PetPoke.Id, PetPoke.Label, PetPoke.Hint));
    }

    [Fact]
    public void A_poke_is_taken_only_by_the_living_calm_visible_pet()
    {
        Assert.True(PetPoke.Allowed(true, Clear, false, false, false, false));
        // The engine's touch is the living pet's: without pet-living there is none.
        Assert.False(PetPoke.Allowed(false, Clear, false, false, false, false));
        // Private mode (and its pose), panic, a full-screen app, the lock screen, sent away.
        Assert.False(PetPoke.Allowed(true, Clear with { Private = true }, false, false, false, false));
        Assert.False(PetPoke.Allowed(true, Clear with { Private = true }, true, false, false, false));
        Assert.False(PetPoke.Allowed(true, Clear, true, false, false, false));
        Assert.False(PetPoke.Allowed(true, Clear with { Panicked = true }, false, false, false, false));
        Assert.False(PetPoke.Allowed(true, Clear with { FullScreen = true }, false, false, false, false));
        Assert.False(PetPoke.Allowed(true, Clear with { Locked = true }, false, false, false, false));
        Assert.False(PetPoke.Allowed(true, Clear with { Quiet = true }, false, false, false, false));
        Assert.False(PetPoke.Allowed(true, Clear with { SwitchOn = false }, false, false, false, false));
        // A card or the typed box open, listening, being dragged.
        Assert.False(PetPoke.Allowed(true, Clear, false, true, false, false));
        Assert.False(PetPoke.Allowed(true, Clear, false, false, true, false));
        Assert.False(PetPoke.Allowed(true, Clear, false, false, false, true));
    }

    [Theory]
    [InlineData("flinch", true, PetPokeReaction.Flinch)]
    [InlineData("", true, PetPokeReaction.Bob)]
    [InlineData("relax", true, PetPokeReaction.Bob)]
    [InlineData("flinch", false, PetPokeReaction.None)]
    [InlineData("", false, PetPokeReaction.None)]
    public void The_pet_answers_once_with_a_flinch_a_bob_or_nothing_when_animations_are_off(string react, bool motion, PetPokeReaction expected) =>
        Assert.Equal(expected, PetPoke.React(react, motion));

    [Fact]
    public void A_right_click_right_after_a_card_closed_is_the_click_that_closed_it()
    {
        Assert.Equal(TimeSpan.FromMilliseconds(500), PetPoke.AfterCard);
    }

    [Fact]
    public void The_flinch_is_Shells_three_steps()
    {
        Assert.Equal(6, PetPoke.FlinchPx);
        Assert.Equal(50, PetPoke.StepMs);
    }

    [Fact]
    public void The_ring_has_a_Poke_line_last_only_for_the_living_pet_and_only_with_the_ring()
    {
        var withPoke = PetRing.Items(true, "Win+Ctrl+Y", "Win+Alt+Y", pokeOn: true);
        Assert.Equal(PetPoke.Id, withPoke[^1].Id);
        Assert.Equal(PetPoke.Hint, withPoke[^1].Hint);
        Assert.Equal(5, withPoke.Count);
        Assert.DoesNotContain(PetRing.Items(true, "a", "b"), i => i.Id == PetPoke.Id);
        // Without the ring the menu is the first slice's two lines, poke or not (a right click pokes instead).
        Assert.Equal([PetRing.Hide, PetRing.TurnOff], PetRing.Items(false, pokeOn: true).Select(i => i.Id));
    }
}
