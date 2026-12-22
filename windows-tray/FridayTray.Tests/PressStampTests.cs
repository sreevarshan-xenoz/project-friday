using FridayTray.Core;
using Xunit;

public class PressStampTests
{
    private static readonly Dictionary<string, string> On = [];
    private static readonly Dictionary<string, string> Off = new() { ["FRIDAY_FEATURES_OFF"] = "ask-timings" };

    [Fact]
    public void Stamps_only_with_the_switch_on_and_neither_private_mode_nor_panic()
    {
        Assert.True(PressStamp.Allowed(On, privateOn: false, panicOn: false));
        Assert.False(PressStamp.Allowed(Off, privateOn: false, panicOn: false));
        Assert.False(PressStamp.Allowed(On, privateOn: true, panicOn: false));
        Assert.False(PressStamp.Allowed(On, privateOn: false, panicOn: true));
        Assert.Null(PressStamp.Take(allowed: false, now: 5_000));
        Assert.Equal(5_000, PressStamp.Take(allowed: true, now: 5_000));
    }

    [Fact]
    public void The_clock_is_the_tick_count_the_daemon_reads_and_a_stamp_taken_before_it_is_of_now()
    {
        var a = PressStamp.Now();
        Thread.Sleep(60);
        var b = PressStamp.Now();
        // Monotonic, to the system timer's step: a stamp from a moment ago is sent as it is.
        Assert.True(b >= a);
        Assert.InRange(b - a, 30, 500);
        var env = PressStamp.ForCtl(a, b, b);
        Assert.Equal([PressStamp.PressEnv, PressStamp.ShownEnv], env.Select(e => e.Key).ToArray());
        Assert.Equal(a.ToString(), env[0].Value);
        Assert.Equal(b.ToString(), env[1].Value);
    }

    [Fact]
    public void Sends_nothing_without_a_press_and_never_a_card_alone()
    {
        Assert.Empty(PressStamp.ForCtl(null, null, 10_000));
        Assert.Empty(PressStamp.ForCtl(null, 9_990, 10_000));
    }

    [Fact]
    public void A_press_with_no_card_is_sent_alone()
    {
        var env = PressStamp.ForCtl(9_900, null, 10_000);
        var only = Assert.Single(env);
        Assert.Equal(PressStamp.PressEnv, only.Key);
        Assert.Equal("9900", only.Value);
    }

    [Fact]
    public void A_stamp_from_the_future_or_older_than_a_minute_is_not_sent()
    {
        Assert.Empty(PressStamp.ForCtl(10_001, null, 10_000));
        Assert.Empty(PressStamp.ForCtl(-5, null, 10_000));
        Assert.Empty(PressStamp.ForCtl(100_000, null, 100_000 + PressStamp.MaxAgeMs + 1));
        Assert.Single(PressStamp.ForCtl(100_000, null, 100_000 + PressStamp.MaxAgeMs));
    }

    [Fact]
    public void A_card_before_its_press_or_in_the_future_is_left_out_but_the_press_stays()
    {
        Assert.Single(PressStamp.ForCtl(9_900, 9_899, 10_000));
        Assert.Single(PressStamp.ForCtl(9_900, 10_001, 10_000));
        Assert.Equal(2, PressStamp.ForCtl(9_900, 9_900, 10_000).Count);
    }

    [Fact]
    public void What_is_sent_is_two_names_and_whole_numbers_only()
    {
        foreach (var (name, value) in PressStamp.ForCtl(9_000, 9_040, 10_000))
        {
            Assert.StartsWith("FRIDAY_", name);
            Assert.Matches("^[0-9]+$", value);
        }
    }

    [Fact]
    public void Only_words_in_hand_are_stamped_a_box_ask_a_screen_ask_and_a_confirmation_have_none()
    {
        // An ask typed into the ask box carries no press (the typing is the person's time); the confirmation
        // that follows an ask is a new question, never a press; AskOptions starts with none.
        Assert.Null(new AskOptions().PressMs);
        var confirm = new AskOptions(PressMs: 9_900) with { ConfirmId = "x", PressMs = null };
        Assert.Null(confirm.PressMs);
        // The stamp is a stamp, not an argument: friday-ctl's command line is unchanged by it.
        Assert.Equal(
            Asking.CtlArguments(AskKind.Plain, "q", "q", null, new AskOptions()),
            Asking.CtlArguments(AskKind.Plain, "q", "q", null, new AskOptions(PressMs: 9_900)));
    }
}
