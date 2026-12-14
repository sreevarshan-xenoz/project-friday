using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PetBubbleTests
{
    private static readonly DateTime T0 = new(2026, 12, 14, 9, 0, 0, DateTimeKind.Utc);

    private static PetSurroundings Around(bool on = true, bool priv = false, bool panic = false, bool full = false, bool locked = false, bool quiet = false) =>
        new(on, priv, panic, full, locked, quiet);

    [Fact]
    public void The_switch_is_listed_and_off_until_its_flag_file_exists()
    {
        Assert.Equal("pet-bubble", PetBubble.SwitchName);
        Assert.Contains(AppSettings.Features, f => f.Name == PetBubble.SwitchName);
        var none = new Dictionary<string, string>();
        Assert.False(PetBubble.IsOn(none, flagExists: false));
        Assert.True(PetBubble.IsOn(none, flagExists: true));
        // The off list wins over the flag file.
        Assert.False(PetBubble.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pet-bubble" }, flagExists: true));
        var paths = new Paths(Path.Combine("C:", "L"), Path.Combine("C:", "A"));
        Assert.Equal(Path.Combine(paths.ConfigDir, "pet-bubble"), PetBubble.FlagFile(paths));
    }

    [Fact]
    public void The_words_are_FRIDAY_Shells()
    {
        Assert.Equal("Ask FRIDAY…", PetBubble.Placeholder);
        Assert.Equal("Ask FRIDAY", PetBubble.BoxName);
        Assert.Equal("Listening", PetBubble.ListeningName);
    }

    [Fact]
    public void The_hold_is_the_hold_on_Win_Y_and_the_limit_is_ctls()
    {
        Assert.Equal(Listening.HoldDelay, PetBubble.HoldTime);
        Assert.Equal(TimeSpan.FromMilliseconds(400), PetBubble.HoldTime);
        Assert.Equal(TimeSpan.FromSeconds(30), PetBubble.MaxHold);
    }

    [Theory]
    [InlineData(false, false, PetClick.Ask)]
    [InlineData(true, false, PetClick.Bubble)]
    // The why card comes first while the pet holds the failure mark, with the switch on or off.
    [InlineData(false, true, PetClick.Why)]
    [InlineData(true, true, PetClick.Why)]
    public void A_click_opens_what_it_did_before_unless_the_switch_is_on(bool bubble, bool marked, PetClick expected) =>
        Assert.Equal(expected, PetBubble.Click(bubble, marked));

    [Theory]
    [InlineData("what time is it", "what time is it")]
    [InlineData("  hello  ", "hello")]
    [InlineData("\t\r\nhi\n", "hi")]
    [InlineData("-help me", "-help me")]
    [InlineData("", null)]
    [InlineData("   ", null)]
    [InlineData(null, null)]
    public void Enter_sends_the_trimmed_text_and_an_empty_box_sends_nothing(string? typed, string? sent) =>
        Assert.Equal(sent, PetBubble.Question(typed));

    [Theory]
    [InlineData(false, true, true, PetTalkGate.Off)]
    [InlineData(true, false, true, PetTalkGate.Off)]
    [InlineData(true, true, false, PetTalkGate.NotSetUp)]
    [InlineData(true, true, true, PetTalkGate.Talk)]
    [InlineData(false, false, false, PetTalkGate.Off)]
    public void A_long_press_listens_only_with_the_switch_hold_to_talk_and_voice_set_up(bool bubble, bool hold, bool installed, PetTalkGate expected) =>
        Assert.Equal(expected, PetBubble.Gate(bubble, hold, installed));

    [Fact]
    public void Private_mode_and_panic_win_over_everything_and_each_other_reason_is_named()
    {
        Assert.Null(PetBubble.Blocker(Around(), bubbleOn: true));
        Assert.Equal(PetHoldEnd.Private, PetBubble.Blocker(Around(priv: true), true));
        Assert.Equal(PetHoldEnd.Panic, PetBubble.Blocker(Around(panic: true), true));
        // Private mode and panic first, even with the switch off and the pet hidden.
        Assert.Equal(PetHoldEnd.Private, PetBubble.Blocker(Around(on: false, priv: true, panic: true, locked: true), false));
        Assert.Equal(PetHoldEnd.Panic, PetBubble.Blocker(Around(on: false, panic: true, locked: true), false));
        Assert.Equal(PetHoldEnd.SwitchOff, PetBubble.Blocker(Around(), bubbleOn: false));
        Assert.Equal(PetHoldEnd.SwitchOff, PetBubble.Blocker(Around(on: false), true));
        Assert.Equal(PetHoldEnd.Locked, PetBubble.Blocker(Around(locked: true), true));
        Assert.Equal(PetHoldEnd.Hidden, PetBubble.Blocker(Around(full: true), true));
        Assert.Equal(PetHoldEnd.Hidden, PetBubble.Blocker(Around(quiet: true), true));
    }

    [Fact]
    public void Only_a_release_and_the_time_limit_send_what_was_said()
    {
        foreach (var end in Enum.GetValues<PetHoldEnd>())
            Assert.Equal(end is PetHoldEnd.Release or PetHoldEnd.Timeout, PetBubble.Sends(end));
    }

    [Fact]
    public void Every_end_ends_the_talk_exactly_once_and_only_a_throw_away_cancels_the_listener()
    {
        foreach (var end in Enum.GetValues<PetHoldEnd>())
        {
            var hold = new PetHold();
            Assert.True(hold.Begin(T0));
            Assert.True(hold.Active);
            Assert.True(hold.End(end), end.ToString());
            Assert.False(hold.Active);
            Assert.Equal(end, hold.Reason);
            Assert.Equal(!PetBubble.Sends(end), hold.Discard.IsCancellationRequested);
            // Ended: a second end changes nothing (the first reason stays).
            Assert.False(hold.End(PetHoldEnd.Escape));
            Assert.Equal(end, hold.Reason);
        }
    }

    [Fact]
    public void Letting_go_ends_it_and_sends()
    {
        var hold = new PetHold();
        hold.Begin(T0);
        Assert.True(hold.Poll(buttonDown: true, escapeDown: false, null, T0.AddSeconds(1)));
        Assert.False(hold.Poll(buttonDown: false, escapeDown: false, null, T0.AddSeconds(2)));
        Assert.Equal(PetHoldEnd.Release, hold.Reason);
        Assert.False(hold.Discard.IsCancellationRequested);
    }

    [Fact]
    public void Esc_ends_it_and_throws_the_words_away()
    {
        var hold = new PetHold();
        hold.Begin(T0);
        Assert.False(hold.Poll(buttonDown: true, escapeDown: true, null, T0.AddSeconds(1)));
        Assert.Equal(PetHoldEnd.Escape, hold.Reason);
        Assert.True(hold.Discard.IsCancellationRequested);
    }

    [Theory]
    [InlineData(PetHoldEnd.Private)]
    [InlineData(PetHoldEnd.Panic)]
    [InlineData(PetHoldEnd.SwitchOff)]
    [InlineData(PetHoldEnd.Hidden)]
    [InlineData(PetHoldEnd.Locked)]
    public void The_surroundings_end_it_and_win_over_a_release_in_the_same_turn(PetHoldEnd blocker)
    {
        var hold = new PetHold();
        hold.Begin(T0);
        // The button came up in the very turn private mode (or panic...) was seen: nothing is sent.
        Assert.False(hold.Poll(buttonDown: false, escapeDown: false, blocker, T0.AddSeconds(1)));
        Assert.Equal(blocker, hold.Reason);
        Assert.True(hold.Discard.IsCancellationRequested);
    }

    [Fact]
    public void The_time_limit_ends_it_at_thirty_seconds_and_sends_as_ctl_does()
    {
        var hold = new PetHold();
        hold.Begin(T0);
        Assert.True(hold.Poll(true, false, null, T0.AddSeconds(29.9)));
        Assert.False(hold.Poll(true, false, null, T0.AddSeconds(30)));
        Assert.Equal(PetHoldEnd.Timeout, hold.Reason);
        Assert.False(hold.Discard.IsCancellationRequested);
    }

    [Fact]
    public void A_second_press_ends_the_talk_and_does_not_start_another()
    {
        var hold = new PetHold();
        Assert.True(hold.Begin(T0));
        Assert.False(hold.Begin(T0.AddSeconds(1)));
        Assert.False(hold.Active);
        Assert.Equal(PetHoldEnd.SecondPress, hold.Reason);
        Assert.True(hold.Discard.IsCancellationRequested);
    }

    [Fact]
    public void A_new_talk_after_an_ended_one_starts_clean()
    {
        var hold = new PetHold();
        hold.Begin(T0);
        hold.End(PetHoldEnd.Escape);
        Assert.True(hold.Discard.IsCancellationRequested);
        Assert.True(hold.Begin(T0.AddMinutes(1)));
        Assert.True(hold.Active);
        Assert.Null(hold.Reason);
        Assert.False(hold.Discard.IsCancellationRequested);
        // The clock restarts with it.
        Assert.True(hold.Poll(true, false, null, T0.AddMinutes(1).AddSeconds(5)));
    }

    [Fact]
    public void A_poll_with_no_talk_does_nothing()
    {
        var hold = new PetHold();
        Assert.False(hold.Poll(false, true, PetHoldEnd.Panic, T0));
        Assert.Null(hold.Reason);
        Assert.False(hold.End(PetHoldEnd.TrayExit));
    }
}
