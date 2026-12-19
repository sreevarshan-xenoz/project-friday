using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class ReflexesTests
{
    // What `friday-ctl reflex list --json` prints.
    private const string Json = """
    {"on":true,"stopped":false,"goals":false,"problem":null,"rules":[
      {"id":"boss","when":"mail needs-you and sender matches *@example.com","then":"tell you","level":"suggest","state":"suggested","state_text":"suggested","fired":0,"accepted":0,"dismissed":0,"undone":0,"accept_pct":null,"last_fired":0,"last_fired_text":"never"},
      {"id":"cal","when":"calendar starts-soon","then":"tell you","level":"auto","state":"shadow","state_text":"shadow, 6d 23h left","fired":4,"accepted":3,"dismissed":1,"undone":0,"accept_pct":75,"last_fired":1800000000,"last_fired_text":"2d ago"}]}
    """;

    [Fact]
    public void The_list_parses_into_switches_and_rules()
    {
        var list = Reflexes.Parse(Json);
        Assert.NotNull(list);
        Assert.True(list.On);
        Assert.False(list.Stopped);
        Assert.False(list.Goals);
        Assert.Null(list.Problem);
        Assert.Equal(["boss", "cal"], list.Rules.Select(r => r.Id));
        Assert.Equal("shadow, 6d 23h left", list.Rules[1].StateText);
        Assert.Null(list.Rules[0].AcceptPct);
        Assert.Equal(75, list.Rules[1].AcceptPct);
    }

    [Fact]
    public void A_rule_reads_in_plain_words()
    {
        var rules = Reflexes.Parse(Json)!.Rules;
        Assert.Equal("When mail needs-you and sender matches *@example.com, tell you. Suggests first · fired 0 · accepted - · last fired never",
            Reflexes.Describe(rules[0]));
        Assert.Equal("When calendar starts-soon, tell you. Automatic · fired 4 · accepted 75% · last fired 2d ago",
            Reflexes.Describe(rules[1]));
    }

    [Theory]
    [InlineData("")]
    [InlineData("Reflexes: no such command")]
    [InlineData("[]")]
    [InlineData("{\"rules\":3}")]
    public void Nothing_readable_is_no_list(string text) => Assert.Null(Reflexes.Parse(text));

    [Fact]
    public void A_problem_is_kept_and_a_rule_with_a_strange_id_is_left_out()
    {
        var list = Reflexes.Parse("""{"on":false,"stopped":true,"goals":true,"problem":"bad file","rules":[{"id":"a&calc"},{"id":"ok"}]}""")!;
        Assert.Equal("bad file", list.Problem);
        Assert.True(list.Stopped && list.Goals && !list.On);
        Assert.Equal(["ok"], list.Rules.Select(r => r.Id));
    }

    [Fact]
    public void The_windows_intro_is_about_windows_and_names_no_linux_command()
    {
        Assert.DoesNotContain("not on Windows yet", Reflexes.WindowsIntro);
        Assert.DoesNotContain("friday reflex", Reflexes.WindowsIntro);
        Assert.DoesNotContain("socket", Reflexes.WindowsIntro);
        Assert.Contains("On Windows", Reflexes.WindowsIntro);
    }

    [Fact]
    public void Switch_state_after_panic_says_to_turn_reflexes_on_again()
    {
        var stopped = new ReflexList(false, true, false, null, []);
        Assert.Contains("turn them on again", Reflexes.SwitchState(stopped));
        Assert.Equal("on", Reflexes.SwitchState(new ReflexList(true, false, false, null, [])));
        Assert.Equal("off", Reflexes.SwitchState(new ReflexList(false, false, false, null, [])));
    }

    [Fact]
    public void Narrowing_commands_run_in_the_page_and_widening_ones_do_not()
    {
        foreach (var args in new[]
        {
            Reflexes.ListArgs, Reflexes.EventsArgs, Reflexes.PausesArgs, Reflexes.TurnOffArgs, Reflexes.GoalsOffArgs,
            Reflexes.PauseArgs("boss"), Reflexes.DisableArgs("boss"), Reflexes.WhyArgs("boss"), Reflexes.ShadowReportArgs("boss"),
        })
            Assert.True(Reflexes.RunsHere(args), string.Join(' ', args));
        foreach (var args in new[]
        {
            Reflexes.TurnOnArgs, Reflexes.GoalsOnArgs, Reflexes.EnableArgs("boss"), Reflexes.RemoveArgs("boss"),
            new[] { "reflex", "add", "--when", "mail.needs-you", "--then", "tell" },
            new[] { "reflex", "source", "forge", "every", "15m" },
            new[] { "reflex", "source", "files", "add", "x" },
            new[] { "digest", "on" },
            new[] { "feature", "reflexes", "on" },
        })
            Assert.False(Reflexes.RunsHere(args), string.Join(' ', args));
    }

    [Fact]
    public void Pause_is_one_day()
        => Assert.Equal(["reflex", "pause", "boss", "1d"], Reflexes.PauseArgs("boss"));

    [Theory]
    [InlineData("")]
    [InlineData("Boss")]
    [InlineData("a b")]
    [InlineData("a&calc")]
    [InlineData("a\"b")]
    [InlineData("0123456789012345678901234567890123")]
    public void A_rule_id_must_be_plain(string id)
    {
        Assert.Throws<ArgumentException>(() => Reflexes.EnableArgs(id));
        Assert.Throws<ArgumentException>(() => Reflexes.PauseArgs(id));
    }

    [Fact]
    public void A_widening_command_goes_to_a_console_that_stays_open()
    {
        const string ctl = @"C:\Program Files\FRIDAY\friday-ctl.exe";
        Assert.Equal("/k \"\"C:\\Program Files\\FRIDAY\\friday-ctl.exe\" reflex enable boss\"", Reflexes.ConsoleCommandLine(ctl, Reflexes.EnableArgs("boss")));
        Assert.Equal("/k \"\"C:\\Program Files\\FRIDAY\\friday-ctl.exe\" reflex remove boss\"", Reflexes.ConsoleCommandLine(ctl, Reflexes.RemoveArgs("boss")));
        Assert.Equal("/k \"\"C:\\Program Files\\FRIDAY\\friday-ctl.exe\" reflex on\"", Reflexes.ConsoleCommandLine(ctl, Reflexes.TurnOnArgs));
        Assert.Equal("/k \"\"C:\\Program Files\\FRIDAY\\friday-ctl.exe\" reflex goals on\"", Reflexes.ConsoleCommandLine(ctl, Reflexes.GoalsOnArgs));
    }

    [Fact]
    public void The_console_is_only_for_widening_reflex_commands_with_plain_words()
    {
        const string ctl = @"C:\FRIDAY\friday-ctl.exe";
        // Something that runs in the page needs no console.
        Assert.Throws<ArgumentException>(() => Reflexes.ConsoleCommandLine(ctl, Reflexes.PauseArgs("boss")));
        // Nothing but a reflex command, and nothing cmd would read as more.
        Assert.Throws<ArgumentException>(() => Reflexes.ConsoleCommandLine(ctl, ["digest", "on"]));
        Assert.Throws<ArgumentException>(() => Reflexes.ConsoleCommandLine(ctl, ["reflex", "enable", "x & calc"]));
        Assert.Throws<ArgumentException>(() => Reflexes.ConsoleCommandLine(ctl, ["reflex", "add", "--when", "mail.needs-you"]));
        Assert.Throws<ArgumentException>(() => Reflexes.ConsoleCommandLine(@"C:\a""b\friday-ctl.exe", Reflexes.TurnOnArgs));
        Assert.Throws<ArgumentException>(() => Reflexes.ConsoleCommandLine(@"%COMSPEC%", Reflexes.TurnOnArgs));
    }

    [Theory]
    [InlineData("on", true, true, false)]
    [InlineData("suggested", true, true, true)]
    [InlineData("shadow", true, true, true)]
    [InlineData("paused", true, true, true)]
    [InlineData("off", false, false, true)]
    [InlineData("never", false, true, true)]
    public void A_rule_gets_the_buttons_that_fit_its_state(string state, bool pause, bool turnOff, bool turnOn)
    {
        var r = new ReflexRule("a", "mail bill", "tell you", "auto", state, state, 0, null, "never");
        Assert.Equal((pause, turnOff, turnOn), Reflexes.Buttons(r));
    }
}
