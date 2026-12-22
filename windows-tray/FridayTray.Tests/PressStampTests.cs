using FridayTray.Core;
using Xunit;

public class PressStampTests : IDisposable
{
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "friday-press-" + Guid.NewGuid().ToString("N"));

    public PressStampTests() => Directory.CreateDirectory(_dir);

    public void Dispose()
    {
        try { Directory.Delete(_dir, true); } catch (IOException) { }
    }

    private Paths P => Paths.FromEnvironment(_dir, _dir, _ => null);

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

    [Fact]
    public void TakeFor_stamps_with_no_file_and_nothing_in_the_way()
    {
        Assert.Equal(7_000, PressStamp.TakeFor(P, 7_000));
        Directory.CreateDirectory(Path.GetDirectoryName(P.EnvFile)!);
        File.WriteAllText(P.EnvFile, "FRIDAY_NOTE=settings\n");
        Assert.Equal(7_000, PressStamp.TakeFor(P, 7_000));
    }

    [Fact]
    public void TakeFor_stamps_nothing_with_the_switch_off_in_friday_env_in_private_mode_or_with_panic_on()
    {
        Directory.CreateDirectory(Path.GetDirectoryName(P.EnvFile)!);
        File.WriteAllText(P.EnvFile, "FRIDAY_FEATURES_OFF=trace,ask-timings\n");
        Assert.Null(PressStamp.TakeFor(P, 7_000));
        File.WriteAllText(P.EnvFile, "FRIDAY_PRIVATE=1\n");
        Assert.Null(PressStamp.TakeFor(P, 7_000));
        File.WriteAllText(P.EnvFile, "");
        Directory.CreateDirectory(P.StateDir);
        File.WriteAllText(PanicSwitch.Marker(P), "");
        Assert.Null(PressStamp.TakeFor(P, 7_000));
    }

    [Fact]
    public void TakeFor_never_throws_out_of_an_ask_when_friday_env_cannot_be_read()
    {
        Directory.CreateDirectory(Path.GetDirectoryName(P.EnvFile)!);
        File.WriteAllText(P.EnvFile, "FRIDAY_NOTE=settings\n");
        // Held open exclusively, as a save or a scan can: reading it fails, and no stamp is taken.
        using var held = new FileStream(P.EnvFile, FileMode.Open, FileAccess.ReadWrite, FileShare.None);
        Assert.Null(PressStamp.TakeFor(P, 7_000));
    }
}
