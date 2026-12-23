using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PressDecisionTests
{
    private static readonly TimeSpan Delay = TimeSpan.FromMilliseconds(400);

    [Theory]
    [InlineData(0u, PressVerdict.Tap)]
    [InlineData(150u, PressVerdict.Tap)]
    [InlineData(399u, PressVerdict.Tap)]
    [InlineData(400u, PressVerdict.Hold)]
    [InlineData(401u, PressVerdict.Hold)]
    [InlineData(2_500u, PressVerdict.Hold)]
    public void A_release_by_its_own_clock_says_tap_or_hold(uint after, PressVerdict expected)
    {
        var d = new PressDecision(10_000, Delay);
        Assert.Equal(expected, d.Release(10_000 + after));
        Assert.True(d.Final);
    }

    [Fact]
    public void A_late_timer_cannot_turn_a_tap_into_a_hold_once_the_release_has_spoken()
    {
        var d = new PressDecision(5_000, Delay);
        Assert.Equal(PressVerdict.Tap, d.Release(5_250));
        // The timer fired late, after the release: its claim changes nothing.
        Assert.Equal(PressVerdict.Tap, d.ClaimHold());
    }

    [Fact]
    public void A_release_that_is_seen_late_still_replaces_the_claim_of_a_late_timer()
    {
        // The timer ran (late, on a busy machine) before the release event was handled; the
        // release's own time says it came at 300 ms: a tap, whatever was claimed meanwhile.
        var d = new PressDecision(5_000, Delay);
        Assert.Equal(PressVerdict.Hold, d.ClaimHold());
        Assert.False(d.Final);
        Assert.Equal(PressVerdict.Tap, d.Release(5_300));
    }

    [Fact]
    public void A_hold_whose_release_is_seen_late_or_whose_recorder_starts_late_is_still_a_hold()
    {
        var d = new PressDecision(5_000, Delay);
        Assert.Equal(PressVerdict.Open, d.Verdict);
        // The recorder started late and says so: a hold, however late.
        Assert.Equal(PressVerdict.Hold, d.ClaimHold());
        Assert.Equal(PressVerdict.Hold, d.Release(5_400));
        // Nothing changes it afterwards, not even a stray claim or a second release.
        Assert.Equal(PressVerdict.Hold, d.ClaimHold());
        Assert.Equal(PressVerdict.Hold, d.Release(5_050));
    }

    [Fact]
    public void A_release_while_the_recorder_is_still_starting_is_decided_without_it()
    {
        // The decision knows nothing of the recorder at all: a release at 120 ms is a tap
        // whether or not the process exists yet.
        var d = new PressDecision(1_000, Delay);
        Assert.Equal(PressVerdict.Tap, d.Release(1_120));
    }

    [Fact]
    public void The_event_clock_may_wrap_and_may_disagree_by_a_tick()
    {
        var press = uint.MaxValue - 100;
        var d = new PressDecision(press, Delay);
        Assert.Equal(PressVerdict.Tap, d.Release(unchecked(press + 300)));
        var early = new PressDecision(1_000, Delay);
        // Earlier than the press: no time at all, so a tap.
        Assert.Equal(PressVerdict.Tap, early.Release(999));
    }

    [Theory]
    [InlineData(true, false, true, true)]
    [InlineData(false, false, true, false)]
    [InlineData(true, true, true, false)]
    [InlineData(true, false, false, false)]
    public void The_microphone_opens_at_the_press_only_with_the_switch_on_panic_off_and_voice_set_up(bool on, bool panic, bool voice, bool expected) =>
        Assert.Equal(expected, PressDecision.OpensAtPress(on, panic, voice));
}
