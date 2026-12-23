using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PressDecisionTests
{
    private static readonly TimeSpan Delay = TimeSpan.FromMilliseconds(400);

    [Theory]
    [InlineData(0u, true, PressVerdict.Open)]
    [InlineData(10u, true, PressVerdict.Open)]
    [InlineData(399u, true, PressVerdict.Open)]
    [InlineData(400u, true, PressVerdict.Hold)]
    [InlineData(401u, true, PressVerdict.Hold)]
    [InlineData(2_500u, true, PressVerdict.Hold)]
    [InlineData(0u, false, PressVerdict.Tap)]
    [InlineData(100u, false, PressVerdict.Tap)]
    [InlineData(399u, false, PressVerdict.Tap)]
    [InlineData(400u, false, PressVerdict.Tap)]
    [InlineData(2_500u, false, PressVerdict.Tap)]
    public void A_look_at_the_key_says_open_hold_or_tap(uint after, bool held, PressVerdict expected) =>
        Assert.Equal(expected, PressDecision.Look(10_000, 10_000 + after, Delay, held));

    [Fact]
    public void The_tick_clock_may_wrap_and_may_disagree_by_a_tick()
    {
        var press = uint.MaxValue - 100;
        Assert.Equal(PressVerdict.Open, PressDecision.Look(press, unchecked(press + 300), Delay, held: true));
        Assert.Equal(PressVerdict.Hold, PressDecision.Look(press, unchecked(press + 450), Delay, held: true));
        // A look earlier than the press: no time at all, still open.
        Assert.Equal(PressVerdict.Open, PressDecision.Look(1_000, 999, Delay, held: true));
    }

    [Theory]
    [InlineData(true, false, true, true)]
    [InlineData(false, false, true, false)]
    [InlineData(true, true, true, false)]
    [InlineData(true, false, false, false)]
    public void The_microphone_opens_at_the_press_only_with_the_switch_on_panic_off_and_voice_set_up(bool on, bool panic, bool voice, bool expected) =>
        Assert.Equal(expected, PressDecision.OpensAtPress(on, panic, voice));
}
