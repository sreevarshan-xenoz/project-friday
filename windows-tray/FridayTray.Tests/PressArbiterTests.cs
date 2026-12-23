using System.Diagnostics;
using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PressArbiterTests
{
    private static readonly TimeSpan Delay = TimeSpan.FromMilliseconds(400);

    /// <summary>A world the test runs by hand: the key (down until <see cref="UpAt"/>), the clock, the desktop; each pause moves the clock on.</summary>
    private sealed class World
    {
        public uint Now = 10_000;
        public uint UpAt = uint.MaxValue;
        public bool Desktop = true;
        /// <summary>How far one pause moves the clock: 10 ms, or more for a thread that got no turn.</summary>
        public Func<uint, uint> Step = _ => 10;
        public readonly List<uint> Looks = new();
        public Action<uint>? OnLook;

        public PressArbiter Arbiter(uint press = 10_000) =>
            new(press, Delay, () => { Looks.Add(Now); OnLook?.Invoke(Now); return Now < UpAt; }, () => Now, () => Desktop);

        public bool Pause(TimeSpan _)
        {
            Now += Step(Now);
            return true;
        }
    }

    [Theory]
    [InlineData(100u)]
    [InlineData(390u)]
    public void A_tap_let_go_before_the_delay_is_a_tap(uint upAfter)
    {
        var w = new World { UpAt = 10_000 + upAfter };
        Assert.Equal(PressOutcome.Tap, w.Arbiter().Watch(w.Pause));
        // Seen within a look of the release, and no look after the delay was needed.
        Assert.True(w.Looks[^1] < 10_000 + upAfter + 20);
    }

    [Fact]
    public void A_hold_is_a_hold_at_the_first_look_at_or_after_the_delay_and_the_watch_ends_there()
    {
        var w = new World();
        Assert.Equal(PressOutcome.Hold, w.Arbiter().Watch(w.Pause));
        Assert.Equal(10_400u, w.Looks[^1]);
        Assert.Equal(41, w.Looks.Count);
    }

    [Fact]
    public void A_hold_let_go_at_the_very_look_after_the_delay_is_still_a_hold()
    {
        // Held at 400 ms (the look at the delay): decided then, the later release changes nothing.
        var w = new World { UpAt = 10_401 };
        Assert.Equal(PressOutcome.Hold, w.Arbiter().Watch(w.Pause));
    }

    [Fact]
    public void A_gap_in_the_looks_that_straddles_the_delay_with_the_key_up_after_it_is_a_tap()
    {
        // Last seen held at 300 ms; the thread got no turn until 500 ms, and the key was up by then:
        // the release time is unknown, so a tap (nothing is transcribed).
        var w = new World { UpAt = 10_450, Step = now => now == 10_300 ? 200u : 10u };
        Assert.Equal(PressOutcome.Tap, w.Arbiter().Watch(w.Pause));
    }

    [Fact]
    public void A_gap_that_straddles_the_delay_with_the_key_still_down_after_it_is_a_hold()
    {
        var w = new World { Step = now => now == 10_300 ? 200u : 10u };
        Assert.Equal(PressOutcome.Hold, w.Arbiter().Watch(w.Pause));
    }

    [Fact]
    public void A_hold_survives_looks_that_are_slow_but_all_see_it_down()
    {
        // 150 ms between looks (a slow machine): still down at 450 ms, a hold.
        var w = new World { UpAt = 11_000, Step = _ => 150 };
        Assert.Equal(PressOutcome.Hold, w.Arbiter().Watch(w.Pause));
    }

    [Fact]
    public async Task A_hold_of_0_8_s_stays_a_hold_when_the_ui_thread_is_held_up_for_a_second()
    {
        // The watch has a thread of its own and the real clock; the "UI" (this test) does not look at it
        // for a second, longer than the whole hold. The answer is there when asked for.
        var clock = Stopwatch.StartNew();
        var press = unchecked((uint)Environment.TickCount);
        var a = new PressArbiter(press, Delay, () => clock.ElapsedMilliseconds < 800, () => unchecked((uint)Environment.TickCount), () => true);
        var watch = Task.Run(() => a.Watch());
        Thread.Sleep(1_000);
        Assert.Equal(PressOutcome.Hold, await watch.WaitAsync(TimeSpan.FromSeconds(20)));
    }

    [Fact]
    public void A_lock_during_the_press_is_a_discard_not_a_tap()
    {
        // The key is not seen (the lock screen has the keyboard), and the desktop is not the user's.
        var w = new World { UpAt = 10_100 };
        w.OnLook = now => { if (now >= 10_050) w.Desktop = false; };
        Assert.Equal(PressOutcome.Discard, w.Arbiter().Watch(w.Pause));
    }

    [Fact]
    public void A_secure_desktop_in_front_when_the_delay_is_over_is_a_discard_even_if_the_key_looks_down()
    {
        var w = new World { Desktop = false };
        Assert.Equal(PressOutcome.Discard, w.Arbiter().Watch(w.Pause));
    }

    [Fact]
    public void A_secure_desktop_with_the_key_up_is_a_discard()
    {
        var w = new World { UpAt = 10_200, Desktop = false };
        Assert.Equal(PressOutcome.Discard, w.Arbiter().Watch(w.Pause));
    }

    [Fact]
    public void A_new_press_or_a_sleep_ends_the_watch_as_a_discard()
    {
        var w = new World();
        var a = w.Arbiter();
        w.OnLook = now => { if (now == 10_200) a.Interrupt(); };
        Assert.Equal(PressOutcome.Discard, a.Watch(w.Pause));
        Assert.True(a.Interrupted);
        // Already interrupted before it starts: no look is taken.
        var late = new World();
        var b = late.Arbiter();
        b.Interrupt();
        Assert.Equal(PressOutcome.Discard, b.Watch(late.Pause));
        Assert.Empty(late.Looks);
    }

    [Fact]
    public async Task An_interrupt_wakes_a_real_watch_at_once()
    {
        // The default pause waits on the interrupt: it ends well before the next look is due.
        var a = new PressArbiter(unchecked((uint)Environment.TickCount), TimeSpan.FromSeconds(30), () => true, () => unchecked((uint)Environment.TickCount), () => true);
        var watch = Task.Run(() => a.Watch());
        a.Interrupt();
        Assert.Equal(PressOutcome.Discard, await watch.WaitAsync(TimeSpan.FromSeconds(5)));
    }
}

public class OpenPressTests
{
    [Fact]
    public async Task A_new_press_ends_the_open_one_and_waits_until_it_has_finished()
    {
        var open = new OpenPress();
        var cancelled = false;
        OpenPress.Entry? entry = null;
        entry = open.Begin(() => cancelled = true);
        Assert.True(open.IsOpen);
        var waiting = open.CancelAndWaitAsync(TimeSpan.FromSeconds(30));
        Assert.True(cancelled);
        Assert.False(waiting.IsCompleted);
        // The earlier press finishes (its stage is released): only then does the new one go on.
        entry.End();
        Assert.True(await waiting.WaitAsync(TimeSpan.FromSeconds(20)));
        Assert.False(open.IsOpen);
    }

    [Fact]
    public async Task The_wait_is_bounded_when_the_earlier_press_never_finishes()
    {
        var open = new OpenPress();
        open.Begin(() => { });
        var gone = new TaskCompletionSource();
        var waiting = open.CancelAndWaitAsync(TimeSpan.FromSeconds(30), _ => gone.Task);
        gone.SetResult();
        Assert.False(await waiting.WaitAsync(TimeSpan.FromSeconds(20)));
    }

    [Fact]
    public async Task A_recording_that_is_being_worked_out_is_not_ended_and_not_waited_for()
    {
        var open = new OpenPress();
        var cancelled = false;
        var entry = open.Begin(() => cancelled = true);
        entry.Closed();
        Assert.False(open.IsOpen);
        Assert.False(open.Cancel());
        Assert.True(await open.CancelAndWaitAsync(TimeSpan.FromSeconds(30)));
        Assert.False(cancelled);
    }

    [Fact]
    public async Task Nothing_open_means_the_new_press_goes_straight_on()
    {
        var open = new OpenPress();
        Assert.True(await open.CancelAndWaitAsync(TimeSpan.FromSeconds(30)));
    }
}
