using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PetProgressTests
{
    private static readonly PetSurroundings Clear = new(SwitchOn: true, Private: false, Panicked: false, FullScreen: false, Locked: false, Quiet: false);
    private static readonly DateTime T0 = new(2026, 12, 14, 12, 0, 0, DateTimeKind.Utc);

    [Fact]
    public void The_switch_is_the_Linux_one_listed_and_off_until_its_flag_file_exists()
    {
        Assert.Equal("pet-progress", PetProgress.SwitchName);
        Assert.Contains(AppSettings.Features, f => f.Name == PetProgress.SwitchName);
        var none = new Dictionary<string, string>();
        Assert.False(PetProgress.IsOn(none, flagExists: false));
        Assert.True(PetProgress.IsOn(none, flagExists: true));
        Assert.False(PetProgress.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-progress" }, flagExists: true));
        var paths = new Paths(Path.Combine("C:", "L"), Path.Combine("C:", "A"));
        Assert.Equal(Path.Combine(paths.ConfigDir, "pet-progress"), PetProgress.FlagFile(paths));
    }

    [Theory]
    [InlineData("observe", 1)]
    [InlineData("attend", 1)]
    [InlineData("investigate", 1)]
    [InlineData("plan", 2)]
    [InlineData("simulate", 2)]
    [InlineData("execute", 2)]
    [InlineData("verify", 3)]
    [InlineData("reflect", 3)]
    [InlineData("consolidate", 3)]
    [InlineData("learn", 3)]
    [InlineData("", 0)]
    [InlineData("dreaming", 0)]
    [InlineData(null, 0)]
    public void A_phase_lights_the_pips_Linux_lights(string? phase, int stage) => Assert.Equal(stage, PetProgress.Stage(phase));

    [Fact]
    public void The_words_are_FRIDAY_Shells()
    {
        Assert.Equal("Working: thinking", PetProgress.Name(1));
        Assert.Equal("Working: working", PetProgress.Name(2));
        Assert.Equal("Working: checking", PetProgress.Name(3));
        Assert.Equal("Working: execute", PetProgress.Tip("execute"));
        Assert.Equal("FRIDAY finished: open the answer", PetProgress.ParcelName);
        Assert.Equal(3, PetProgress.Pips);
    }

    [Fact]
    public void Pips_show_only_with_the_switch_and_a_pet_that_is_on_screen_free_and_not_away()
    {
        Assert.True(PetProgress.Shown(true, Clear, holdingApproval: false, listening: false, away: false));
        Assert.False(PetProgress.Shown(false, Clear, false, false, false));
        Assert.False(PetProgress.Shown(true, Clear with { Private = true }, false, false, false));
        Assert.False(PetProgress.Shown(true, Clear with { Panicked = true }, false, false, false));
        Assert.False(PetProgress.Shown(true, Clear with { FullScreen = true }, false, false, false));
        Assert.False(PetProgress.Shown(true, Clear, holdingApproval: true, false, false));
        Assert.False(PetProgress.Shown(true, Clear, false, listening: true, false));
        Assert.False(PetProgress.Shown(true, Clear, false, false, away: true));
    }

    [Fact]
    public void No_goal_no_pips()
    {
        var p = new PetPips();
        p.Update(true, working: false, "", "", "", shown: true, T0);
        Assert.Equal(0, p.Stage);
        Assert.False(p.Parcel);
    }

    [Fact]
    public void One_pip_then_two_then_three_as_the_phase_changes_and_never_back_within_a_goal()
    {
        var p = new PetPips();
        p.Update(true, true, "g1", "observe", "", true, T0);
        Assert.Equal(1, p.Stage);
        p.Update(true, true, "g1", "plan", "", true, T0);
        Assert.Equal(2, p.Stage);
        p.Update(true, true, "g1", "verify", "", true, T0);
        Assert.Equal(3, p.Stage);
        // A phase that is earlier again does not take a pip away; an unknown one changes nothing.
        p.Update(true, true, "g1", "observe", "", true, T0);
        Assert.Equal(3, p.Stage);
        p.Update(true, true, "g1", "", "", true, T0);
        Assert.Equal(3, p.Stage);
    }

    [Fact]
    public void Asking_again_with_the_same_state_changes_nothing()
    {
        var p = new PetPips();
        for (var i = 0; i < 5; i++)
            p.Update(true, true, "g1", "plan", "", true, T0.AddSeconds(i * 2));
        Assert.Equal(2, p.Stage);
        Assert.False(p.Parcel);
    }

    [Fact]
    public void A_new_goal_starts_again_from_its_own_phase()
    {
        var p = new PetPips();
        p.Update(true, true, "g1", "verify", "", true, T0);
        Assert.Equal(3, p.Stage);
        p.Update(true, true, "g2", "observe", "", true, T0.AddSeconds(2));
        Assert.Equal(1, p.Stage);
    }

    [Fact]
    public void The_pips_are_gone_when_the_goal_ends_and_a_goal_that_completed_leaves_a_parcel()
    {
        var p = new PetPips();
        p.Update(true, true, "g1", "execute", "", true, T0);
        p.Update(true, working: false, "", "", "completed", true, T0.AddSeconds(2));
        Assert.Equal(0, p.Stage);
        Assert.True(p.Parcel);
        // The tick again: still there; a click takes it.
        p.Update(true, false, "", "", "completed", true, T0.AddSeconds(4));
        Assert.True(p.Parcel);
        p.Take();
        Assert.False(p.Parcel);
        p.Update(true, false, "", "", "completed", true, T0.AddSeconds(6));
        Assert.False(p.Parcel);
    }

    [Theory]
    [InlineData("failed")]
    [InlineData("cancelled")]
    [InlineData("")]
    public void A_goal_that_did_not_complete_leaves_no_parcel(string outcome)
    {
        var p = new PetPips();
        p.Update(true, true, "g1", "execute", "", true, T0);
        p.Update(true, false, "", "", outcome, true, T0.AddSeconds(2));
        Assert.False(p.Parcel);
    }

    [Fact]
    public void The_outcome_word_is_matched_without_regard_to_case()
    {
        var p = new PetPips();
        p.Update(true, true, "g1", "execute", "", true, T0);
        p.Update(true, false, "", "", "Completed", true, T0.AddSeconds(2));
        Assert.True(p.Parcel);
    }

    [Fact]
    public void An_old_completed_goal_does_not_leave_a_parcel_when_nothing_just_ended()
    {
        var p = new PetPips();
        p.Update(true, false, "", "", "completed", true, T0);
        Assert.False(p.Parcel);
    }

    [Fact]
    public void The_parcel_goes_on_the_next_ask_or_after_a_minute()
    {
        var p = new PetPips();
        p.Update(true, true, "g1", "execute", "", true, T0);
        p.Update(true, false, "", "", "completed", true, T0.AddSeconds(2));
        p.Update(true, false, "", "", "completed", true, T0.AddSeconds(60));
        Assert.True(p.Parcel);
        p.Update(true, false, "", "", "completed", true, T0.AddSeconds(63));
        Assert.False(p.Parcel);
        // Next ask.
        var q = new PetPips();
        q.Update(true, true, "g1", "execute", "", true, T0);
        q.Update(true, false, "", "", "completed", true, T0.AddSeconds(2));
        q.Update(true, true, "g2", "observe", "", true, T0.AddSeconds(4));
        Assert.False(q.Parcel);
        Assert.Equal(1, q.Stage);
    }

    [Fact]
    public void A_goal_that_ends_while_the_pips_may_not_be_shown_leaves_no_parcel()
    {
        var p = new PetPips();
        p.Update(true, true, "g1", "execute", "", true, T0);
        p.Update(true, false, "", "", "completed", shown: false, T0.AddSeconds(2));
        Assert.False(p.Parcel);
        p.Update(true, false, "", "", "completed", shown: true, T0.AddSeconds(4));
        Assert.False(p.Parcel);
    }

    [Fact]
    public void Switching_off_clears_everything_and_remembers_nothing()
    {
        var p = new PetPips();
        p.Update(true, true, "g1", "execute", "", true, T0);
        p.Update(true, false, "", "", "completed", true, T0.AddSeconds(2));
        Assert.True(p.Parcel);
        p.Update(false, false, "", "", "completed", true, T0.AddSeconds(4));
        Assert.False(p.Parcel);
        Assert.Equal(0, p.Stage);
        // Back on with the old outcome still in state.json: no parcel from a goal it never saw end.
        p.Update(true, false, "", "", "completed", true, T0.AddSeconds(6));
        Assert.False(p.Parcel);
    }
}
