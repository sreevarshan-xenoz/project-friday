using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PetReactionsTests
{
    private static readonly PetSurroundings Clear = new(SwitchOn: true, Private: false, Panicked: false, FullScreen: false, Locked: false, Quiet: false);
    private static readonly DateTime T0 = new(2026, 12, 15, 9, 0, 0, DateTimeKind.Utc);

    private static bool May(PetSurroundings s, bool card = false, bool listening = false, bool dragging = false, bool holding = false,
        bool privatePose = false, bool busy = false, bool egg = false, bool motion = true) =>
        PetReactions.May(s, card, listening, dragging, holding, privatePose, busy, egg, motion);

    [Fact]
    public void The_switch_is_the_Linux_one_on_unless_switched_off_and_it_needs_pet_life()
    {
        Assert.Equal("pet-reactions", PetReactions.SwitchName);
        Assert.Contains(AppSettings.Features, f => f.Name == PetReactions.SwitchName);
        var none = new Dictionary<string, string>();
        Assert.True(PetReactions.IsOn(none));
        Assert.False(PetReactions.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-reactions" }));
        // FRIDAY_FEATURES_OFF wins, and so does pet-life being off (Linux: pet.lives).
        Assert.False(PetReactions.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-life" }));
        Assert.False(PetReactions.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "desktop-pet,pet-reactions" }));
        Assert.True(PetReactions.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-speech" }));
        // Quiet preset turns it off, as Linux's quiet list does.
        Assert.Contains("pet-reactions", QuietPreset.OffSwitches);
    }

    [Fact]
    public void The_charger_plugged_in_hops_and_unplugged_stirs()
    {
        Assert.Equal(PetReaction.Hop, PetReactions.ForPower(before: true, now: false));
        Assert.Equal(PetReaction.Stir, PetReactions.ForPower(before: false, now: true));
        Assert.Equal(PetMove.Happy, PetReactions.Move(PetReaction.Hop));
        Assert.Equal(PetMove.Idle, PetReactions.Move(PetReaction.Stir));
    }

    [Fact]
    public void A_battery_level_change_or_an_unknown_charger_is_not_a_reaction()
    {
        // A status event that did not change the charger (the level dropped), and a machine with no battery.
        Assert.Equal(PetReaction.None, PetReactions.ForPower(true, true));
        Assert.Equal(PetReaction.None, PetReactions.ForPower(false, false));
        Assert.Equal(PetReaction.None, PetReactions.ForPower(null, false));
        Assert.Equal(PetReaction.None, PetReactions.ForPower(true, null));
        Assert.Equal(PetReaction.None, PetReactions.ForPower(null, null));
    }

    [Fact]
    public void The_network_dropping_stirs_and_coming_back_is_the_returns_own_rule()
    {
        Assert.Equal(PetReaction.Stir, PetReactions.ForNetwork(before: true, now: false));
        Assert.Equal(PetReaction.None, PetReactions.ForNetwork(before: false, now: true));
        Assert.Equal(PetReaction.None, PetReactions.ForNetwork(true, true));
        Assert.Equal(PetReaction.None, PetReactions.ForNetwork(false, false));
        Assert.True(PetReactions.IsReturn(before: false, now: true));
        Assert.False(PetReactions.IsReturn(true, false));
        Assert.False(PetReactions.IsReturn(true, true));
        Assert.False(PetReactions.IsReturn(false, false));
    }

    [Fact]
    public void A_drop_then_the_return_after_four_seconds_hops_once()
    {
        var r = new PetReactor();
        r.Dropped(T0);
        Assert.True(r.TakeBack(switchOn: true, may: true, T0.AddSeconds(4)));
        // The drop is spent: a second return with no new drop does nothing.
        Assert.False(r.TakeBack(true, true, T0.AddSeconds(10)));
    }

    [Fact]
    public void A_return_with_no_drop_seen_does_nothing_at_start_or_after_forgetting()
    {
        var r = new PetReactor();
        Assert.False(r.TakeBack(true, true, T0));
        r.Dropped(T0);
        r.Forget();
        Assert.False(r.TakeBack(true, true, T0.AddSeconds(30)));
    }

    [Fact]
    public void A_return_within_three_seconds_of_the_drop_is_a_flapping_link()
    {
        Assert.Equal(TimeSpan.FromSeconds(3), PetReactor.Flap);
        var r = new PetReactor();
        r.Dropped(T0);
        Assert.False(r.TakeBack(true, true, T0.AddSeconds(2)));
        Assert.False(r.TakeBack(true, true, T0.AddSeconds(3) - TimeSpan.FromMilliseconds(1)));
        // The flap used up nothing: the same drop's return at 3 s hops.
        Assert.True(r.TakeBack(true, true, T0.AddSeconds(3)));
    }

    [Fact]
    public void A_second_return_within_five_minutes_is_dropped_and_the_next_after_five_hops()
    {
        var r = new PetReactor();
        r.Dropped(T0);
        Assert.True(r.TakeBack(true, true, T0.AddSeconds(4)));
        r.Dropped(T0.AddSeconds(60));
        Assert.False(r.TakeBack(true, true, T0.AddSeconds(70)));
        r.Dropped(T0.AddMinutes(4));
        Assert.False(r.TakeBack(true, true, T0.AddSeconds(4) + PetReactions.Cooldown - TimeSpan.FromMilliseconds(1)));
        r.Dropped(T0.AddMinutes(6));
        Assert.True(r.TakeBack(true, true, T0.AddMinutes(6).AddSeconds(4)));
    }

    [Fact]
    public void A_drops_stir_right_before_does_not_block_the_return_and_the_return_does_not_block_a_drop()
    {
        var r = new PetReactor();
        r.Dropped(T0);
        Assert.True(r.Take(PetReaction.Stir, true, true, T0));
        Assert.True(r.TakeBack(true, true, T0.AddSeconds(4)));
        // The shared five minutes is the drop's and the charger's, not the return's.
        r.Dropped(T0.AddSeconds(20));
        Assert.False(r.Take(PetReaction.Stir, true, true, T0.AddSeconds(20)));
        var back = new PetReactor();
        back.Dropped(T0);
        Assert.True(back.TakeBack(true, true, T0.AddSeconds(5)));
        Assert.True(back.Take(PetReaction.Hop, true, true, T0.AddSeconds(6)));
    }

    [Fact]
    public void Every_quiet_rule_blocks_the_return_and_does_not_use_up_its_five_minutes()
    {
        var quiet = new (string Name, bool On, bool May)[]
        {
            ("switch off", false, true),
            ("pet may not", true, false),
        };
        foreach (var (name, on, may) in quiet)
        {
            var r = new PetReactor();
            r.Dropped(T0);
            Assert.False(r.TakeBack(on, may, T0.AddSeconds(10)), name);
            // Refused, not kept: it used up nothing, and a later return after a new drop hops at once.
            r.Dropped(T0.AddSeconds(20));
            Assert.True(r.TakeBack(true, true, T0.AddSeconds(30)), name);
        }
        // The rules themselves (the same May as for every reaction) refuse each case.
        Assert.False(May(Clear with { Private = true }));
        Assert.False(May(Clear, privatePose: true));
        Assert.False(May(Clear with { Panicked = true }));
        Assert.False(May(Clear with { FullScreen = true }));
        Assert.False(May(Clear with { Locked = true }));
        Assert.False(May(Clear, card: true));
        Assert.False(May(Clear, listening: true));
        Assert.False(May(Clear, dragging: true));
        Assert.False(May(Clear, holding: true));
        Assert.False(May(Clear, egg: true));
        Assert.False(May(Clear, motion: false));
        Assert.False(May(Clear, busy: true));
    }

    [Fact]
    public void It_reacts_once_then_waits_five_minutes()
    {
        Assert.Equal(TimeSpan.FromMinutes(5), PetReactions.Cooldown);
        var r = new PetReactor();
        Assert.True(r.Take(PetReaction.Hop, switchOn: true, may: true, T0));
        // Within the cooldown a second one (either kind) is dropped, not kept for later.
        Assert.False(r.Take(PetReaction.Stir, true, true, T0.AddSeconds(1)));
        Assert.False(r.Take(PetReaction.Hop, true, true, T0.AddMinutes(5) - TimeSpan.FromMilliseconds(1)));
        // At five minutes it may again, and that one starts the next five.
        Assert.True(r.Take(PetReaction.Stir, true, true, T0.AddMinutes(5)));
        Assert.False(r.Take(PetReaction.Hop, true, true, T0.AddMinutes(9)));
        Assert.True(r.Take(PetReaction.Hop, true, true, T0.AddMinutes(10)));
    }

    [Fact]
    public void A_reaction_that_was_refused_does_not_start_the_cooldown()
    {
        var r = new PetReactor();
        Assert.False(r.Take(PetReaction.Hop, switchOn: true, may: false, T0));
        Assert.False(r.Take(PetReaction.Hop, switchOn: false, may: true, T0));
        Assert.False(r.Take(PetReaction.None, true, true, T0));
        // None of those used up the five minutes.
        Assert.True(r.Take(PetReaction.Hop, true, true, T0.AddSeconds(2)));
    }

    [Fact]
    public void Nothing_in_private_mode_not_even_the_private_pose()
    {
        var priv = Clear with { Private = true };
        Assert.False(May(priv));
        Assert.False(May(priv, privatePose: true));
        Assert.True(May(Clear));
    }

    [Fact]
    public void Nothing_after_panic_behind_a_full_screen_window_while_locked_or_sent_away_or_with_the_pet_off()
    {
        Assert.False(May(Clear with { Panicked = true }));
        Assert.False(May(Clear with { FullScreen = true }));
        Assert.False(May(Clear with { Locked = true }));
        Assert.False(May(Clear with { Quiet = true }));
        Assert.False(May(Clear with { SwitchOn = false }));
    }

    [Fact]
    public void Nothing_while_a_card_is_open_it_listens_it_is_dragged_or_it_holds_an_approval()
    {
        Assert.False(May(Clear, card: true));
        Assert.False(May(Clear, listening: true));
        Assert.False(May(Clear, dragging: true));
        Assert.False(May(Clear, holding: true));
    }

    [Fact]
    public void Nothing_while_another_move_plays_as_an_egg_or_with_animations_off()
    {
        Assert.False(May(Clear, busy: true));
        Assert.False(May(Clear, egg: true));
        Assert.False(May(Clear, motion: false));
    }

    [Fact]
    public void The_living_pet_plays_the_sheet_once_only_when_nothing_else_does()
    {
        var life = new LivingPet();
        Assert.True(life.React(PetReaction.Hop, motion: true));
        Assert.Equal(PetMove.Happy, life.Move);
        var look = life.Look();
        Assert.Equal("happy", look.Sheet);
        Assert.True(look.Playing);
        Assert.False(look.Loop);
        // Another one waits for it to end.
        Assert.False(life.React(PetReaction.Stir, motion: true));
        life.End();
        Assert.True(life.React(PetReaction.Stir, motion: true));
        Assert.Equal("idle", life.Look().Sheet);
        life.End();
        Assert.False(life.React(PetReaction.None, motion: true));
        Assert.False(life.React(PetReaction.Hop, motion: false));
        Assert.Equal(PetMove.None, life.Move);
    }

    [Fact]
    public void A_pet_that_works_or_walks_is_not_interrupted()
    {
        var life = new LivingPet();
        life.Pose(PetPose.Idle, PetPose.Think, motion: true, T0);
        Assert.False(life.React(PetReaction.Hop, motion: true));
        Assert.Equal(PetMove.Think, life.Move);
    }

    [Fact]
    public void The_engine_saying_egg_is_known_for_the_rules()
    {
        var life = new LivingPet();
        Assert.False(life.Egg);
        life.Read(new PetLifeAnswer(false, "iris", true, false, "teen", [], false, "calm", 100, "", ""));
        Assert.True(life.Egg);
        life.Reset();
        Assert.False(life.Egg);
    }
}
