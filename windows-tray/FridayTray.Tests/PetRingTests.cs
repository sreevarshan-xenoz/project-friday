using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PetRingTests
{
    private static PetFailInput Input(double done, string outcome, bool on = true, bool present = true, bool working = false, bool priv = false) =>
        new(on, present, working, priv, done, outcome);

    [Fact]
    public void The_switch_is_listed_and_off_until_its_flag_file_exists()
    {
        Assert.Equal("pet-ring", PetRing.SwitchName);
        Assert.Contains(AppSettings.Features, f => f.Name == PetRing.SwitchName);
        var none = new Dictionary<string, string>();
        Assert.False(PetRing.IsOn(none, flagExists: false));
        Assert.True(PetRing.IsOn(none, flagExists: true));
        // The off list wins over the flag file.
        Assert.False(PetRing.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-ring" }, flagExists: true));
        var paths = new Paths(Path.Combine("C:", "L"), Path.Combine("C:", "A"));
        Assert.Equal(Path.Combine(paths.ConfigDir, "pet-ring"), PetRing.FlagFile(paths));
    }

    [Theory]
    [InlineData("failed", true)]
    [InlineData("Failed", true)]
    [InlineData("error", true)]
    [InlineData("aborted", true)]
    [InlineData("cancelled", false)]
    [InlineData("canceled", false)]
    [InlineData("completed", false)]
    [InlineData("paused", false)]
    [InlineData("recoverable", false)]
    [InlineData("", false)]
    [InlineData(null, false)]
    public void Only_a_failure_is_one_and_a_cancel_is_not(string? outcome, bool failed) =>
        Assert.Equal(failed, PetRing.Failed(outcome));

    [Fact]
    public void A_failure_from_before_the_first_look_is_not_news_but_the_next_one_is()
    {
        var mark = new PetFailMark();
        mark.Update(Input(100, "failed"));
        Assert.False(mark.Marked);
        mark.Update(Input(100, "failed"));
        Assert.False(mark.Marked);
        mark.Update(Input(200, "failed"));
        Assert.True(mark.Marked);
        // Still there on the next ticks.
        mark.Update(Input(200, "failed"));
        Assert.True(mark.Marked);
    }

    [Fact]
    public void A_new_ask_clears_it_and_an_ask_that_ends_well_keeps_it_clear()
    {
        var mark = new PetFailMark();
        mark.Update(Input(100, "completed"));
        mark.Update(Input(200, "failed"));
        Assert.True(mark.Marked);
        mark.Update(Input(200, "failed", working: true));
        Assert.False(mark.Marked);
        mark.Update(Input(300, "completed"));
        Assert.False(mark.Marked);
    }

    [Fact]
    public void An_ask_that_ends_before_the_tray_saw_it_work_still_replaces_the_mark()
    {
        var mark = new PetFailMark();
        mark.Update(Input(100, "completed"));
        mark.Update(Input(200, "failed"));
        // Another ask finished well between two ticks: the newer end wins.
        mark.Update(Input(300, "completed"));
        Assert.False(mark.Marked);
    }

    [Fact]
    public void A_cancel_is_not_a_failure()
    {
        var mark = new PetFailMark();
        mark.Update(Input(100, "completed"));
        mark.Update(Input(200, "cancelled"));
        Assert.False(mark.Marked);
    }

    [Fact]
    public void A_goal_that_ends_while_the_tray_is_looking_at_it_work_is_judged_when_it_ends()
    {
        var mark = new PetFailMark();
        mark.Update(Input(100, "completed", working: true));
        mark.Update(Input(100, "completed", working: true));
        mark.Update(Input(200, "failed"));
        Assert.True(mark.Marked);
    }

    [Fact]
    public void Close_clears_it_and_the_next_failure_marks_again()
    {
        var mark = new PetFailMark();
        mark.Update(Input(100, "completed"));
        mark.Update(Input(200, "failed"));
        mark.Dismiss();
        Assert.False(mark.Marked);
        mark.Update(Input(200, "failed"));
        Assert.False(mark.Marked);
        mark.Update(Input(300, "failed"));
        Assert.True(mark.Marked);
    }

    [Fact]
    public void Private_mode_clears_it_and_a_failure_while_private_leaves_none()
    {
        var mark = new PetFailMark();
        mark.Update(Input(100, "completed"));
        mark.Update(Input(200, "failed"));
        mark.Update(Input(200, "failed", priv: true));
        Assert.False(mark.Marked);
        mark.Update(Input(300, "failed", priv: true));
        Assert.False(mark.Marked);
        mark.Update(Input(300, "failed"));
        Assert.False(mark.Marked);
    }

    [Fact]
    public void Turning_the_switch_off_clears_it_and_a_failure_while_off_is_not_news_when_it_comes_back()
    {
        var mark = new PetFailMark();
        mark.Update(Input(100, "completed"));
        mark.Update(Input(200, "failed"));
        mark.Update(Input(200, "failed", on: false));
        Assert.False(mark.Marked);
        mark.Update(Input(300, "failed", on: false));
        mark.Update(Input(300, "failed"));
        Assert.False(mark.Marked);
        mark.Update(Input(400, "failed"));
        Assert.True(mark.Marked);
    }

    [Fact]
    public void An_unreadable_state_changes_nothing()
    {
        var mark = new PetFailMark();
        mark.Update(Input(100, "completed"));
        mark.Update(Input(200, "failed"));
        mark.Update(Input(0, "", present: false));
        Assert.True(mark.Marked);
        mark.Update(Input(200, "failed"));
        Assert.True(mark.Marked);
    }

    [Fact]
    public void The_why_text_is_fix_its_own_words_and_never_anything_else()
    {
        var said = "What went wrong: There is no working AI key or provider.\nWhat to do: Run `friday setup-ai`.\n";
        Assert.Equal(said.Trim(), PetRing.WhyText(said));
        Assert.Equal(PetRing.NoReason, PetRing.WhyText("The last ask did not fail, so there is nothing to fix."));
        Assert.Equal(PetRing.NoReason, PetRing.WhyText("HTTP 500 from https://api.example.com/v1: upstream exploded"));
        Assert.Equal(PetRing.NoReason, PetRing.WhyText(""));
        Assert.Equal(PetRing.NoReason, PetRing.WhyText(null));
    }

    [Fact]
    public void Retry_asks_the_question_without_its_attached_context()
    {
        Assert.Equal("what is this?", PetRing.Question("what is this?\n\n[Selected text]\nfoo"));
        Assert.Equal("explain", PetRing.Question("explain\r\n\r\nUse this text as context:\nfoo"));
        Assert.Equal("plain", PetRing.Question("  plain "));
        Assert.Equal("", PetRing.Question(null));
    }

    [Fact]
    public void Without_the_switch_the_menu_is_the_first_slices_two_lines()
    {
        var items = PetRing.Items(ringOn: false, "Win+Ctrl+Y", "Win+Alt+Y");
        Assert.Equal(["hide", "off"], items.Select(i => i.Id));
        Assert.Equal(["Hide for an hour", "Turn the pet off"], items.Select(i => i.Label));
        Assert.All(items, i => Assert.Equal("", i.Hint));
    }

    [Fact]
    public void With_the_switch_the_ring_asks_about_the_screen_and_the_selection_then_hides_or_turns_off()
    {
        var items = PetRing.Items(ringOn: true, "Win+Ctrl+Y", "Win+Alt+Y");
        Assert.Equal(["screen", "selection", "hide", "off"], items.Select(i => i.Id));
        Assert.Equal(["What's on screen", "Summarise selection", "Hide for an hour", "Turn the pet off"], items.Select(i => i.Label));
        Assert.Equal("Win+Ctrl+Y", items[0].Hint);
        Assert.Equal("Win+Alt+Y", items[1].Hint);
        Assert.All(items, i => Assert.NotEqual("", i.Hint));
    }

    [Fact]
    public void An_ask_line_without_a_shortcut_points_at_the_tray_menu()
    {
        var items = PetRing.Items(ringOn: true);
        Assert.Contains("Tray menu", items[0].Hint);
        Assert.Contains("Tray menu", items[1].Hint);
    }

    [Fact]
    public void The_ring_has_no_line_for_what_Windows_does_not_have_yet()
    {
        var ids = PetRing.Items(ringOn: true).Select(i => i.Id);
        Assert.DoesNotContain("panic", ids);
        Assert.DoesNotContain("private", ids);
        Assert.DoesNotContain("poke", ids);
    }
}
