using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PressArbiterTests
{
    private static readonly TimeSpan Delay = TimeSpan.FromMilliseconds(400);
    private static readonly TimeSpan Grace = TimeSpan.FromMilliseconds(100);

    /// <summary>A world the test runs by hand: the key, the clock, the desktop and waits that end when the test says.</summary>
    private sealed class World
    {
        public bool Held = true, Desktop = true;
        public uint Now = 10_000;
        public readonly List<TaskCompletionSource> Waits = new();

        public PressArbiter Arbiter(uint press = 10_000) =>
            new(new PressDecision(press, Delay), () => Held, () => Now, () => Desktop, _ =>
            {
                var w = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
                lock (Waits) Waits.Add(w);
                return w.Task;
            });

        /// <summary>Lets the n-th wait run out.</summary>
        public void Expire(int n)
        {
            SpinWait.SpinUntil(() => { lock (Waits) return Waits.Count > n; }, 5_000);
            Waits[n].TrySetResult();
        }
    }

    private static async Task<T> Within<T>(Task<T> t) =>
        await t.WaitAsync(TimeSpan.FromSeconds(20));

    [Fact]
    public async Task A_key_up_event_before_the_delay_is_a_tap_even_if_everything_else_is_late()
    {
        var w = new World { Now = 10_900 };
        var a = w.Arbiter();
        var decided = a.DecideAsync(10_000, Delay, Grace);
        a.KeyUp(10_250);
        Assert.Equal(PressOutcome.Tap, await Within(decided));
    }

    [Fact]
    public async Task A_hold_stays_a_hold_when_the_ui_side_was_held_up_for_a_second()
    {
        // The key was down 0.8 s. The hook (its own thread) saw the key-up at once, while the UI thread was
        // busy for 1 s and only then asked for the verdict: the event's own time decides, not the late look.
        var w = new World { Held = false, Now = 11_800 };
        var a = w.Arbiter();
        var hook = new Thread(() => a.KeyUp(10_800));
        hook.Start();
        hook.Join();
        Assert.Equal(PressOutcome.Hold, await Within(a.DecideAsync(10_000, Delay, Grace)));
    }

    [Fact]
    public async Task A_key_up_event_after_the_delay_is_a_hold()
    {
        var w = new World();
        var a = w.Arbiter();
        var decided = a.DecideAsync(10_000, Delay, Grace);
        a.KeyUp(10_650);
        Assert.Equal(PressOutcome.Hold, await Within(decided));
    }

    [Fact]
    public async Task The_delay_over_with_the_key_still_down_is_a_hold()
    {
        var w = new World { Now = 10_400 };
        var decided = w.Arbiter().DecideAsync(10_000, Delay, Grace);
        w.Expire(0);
        Assert.Equal(PressOutcome.Hold, await Within(decided));
    }

    [Fact]
    public async Task No_key_up_event_and_no_longer_held_is_a_tap_never_a_hold()
    {
        // A hook Windows dropped, or one that never came: at the delay the key is up and nothing was heard of it.
        var w = new World { Now = 10_400 };
        var decided = w.Arbiter().DecideAsync(10_000, Delay, Grace);
        w.Held = false;
        w.Expire(0);
        w.Expire(1);
        Assert.Equal(PressOutcome.Tap, await Within(decided));
    }

    [Fact]
    public async Task A_key_up_event_that_comes_within_the_grace_wins_over_the_silence()
    {
        var w = new World { Now = 10_400 };
        var a = w.Arbiter();
        var decided = a.DecideAsync(10_000, Delay, Grace);
        w.Held = false;
        w.Expire(0);
        SpinWait.SpinUntil(() => { lock (w.Waits) return w.Waits.Count > 1; }, 5_000);
        a.KeyUp(10_300);
        Assert.Equal(PressOutcome.Tap, await Within(decided));
    }

    [Fact]
    public async Task A_lock_during_the_press_discards_it()
    {
        var w = new World();
        var a = w.Arbiter();
        var decided = a.DecideAsync(10_000, Delay, Grace);
        a.Interrupt();
        Assert.Equal(PressOutcome.Discard, await Within(decided));
        // An interrupt before the verdict is asked for is just as final.
        var b = w.Arbiter();
        b.Interrupt();
        Assert.Equal(PressOutcome.Discard, await Within(b.DecideAsync(10_000, Delay, Grace)));
    }

    [Fact]
    public async Task A_key_that_is_up_on_a_desktop_that_is_not_the_users_is_discarded_not_a_tap_or_a_hold()
    {
        // A UAC prompt or the lock screen: no key-up event reaches the hook and the key reads as up.
        var w = new World { Now = 10_400 };
        var decided = w.Arbiter().DecideAsync(10_000, Delay, Grace);
        w.Held = false;
        w.Desktop = false;
        w.Expire(0);
        w.Expire(1);
        Assert.Equal(PressOutcome.Discard, await Within(decided));
    }

    [Fact]
    public async Task A_key_that_is_up_when_first_looked_at_is_not_a_hold_even_long_after_the_press()
    {
        // The release came before the hook was in place and the machine is slow: the clock says well past the delay.
        var w = new World { Held = false, Now = 12_000 };
        var decided = w.Arbiter().DecideAsync(10_000, Delay, Grace);
        w.Expire(0);
        Assert.Equal(PressOutcome.Tap, await Within(decided));
    }

    [Fact]
    public async Task A_press_ended_by_a_new_one_after_the_hold_began_is_a_discard_for_whoever_asks_again()
    {
        var w = new World { Now = 10_400 };
        var a = w.Arbiter();
        var decided = a.DecideAsync(10_000, Delay, Grace);
        w.Expire(0);
        Assert.Equal(PressOutcome.Hold, await Within(decided));
        a.Interrupt();
        Assert.True(a.Interrupted);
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
