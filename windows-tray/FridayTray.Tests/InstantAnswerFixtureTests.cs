using System.Globalization;
using System.Text.Json.Nodes;
using FridayTray.Core;
using Xunit;

/// <summary>
/// The shared golden fixtures (tests/fixtures/instant-answers.json): phrase -> the action the local
/// path takes, or none. The Linux CLI check runs the same file against packaging/linux/friday. This
/// tests the parse only; nothing here changes volume, timers or anything else on the machine.
/// </summary>
public class InstantAnswerFixtureTests
{
    private static readonly JsonArray Cases =
        JsonNode.Parse(File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "instant-answers.json")))!["cases"]!.AsArray();

    public static IEnumerable<object[]> Phrases() => Enumerable.Range(0, Cases.Count).Select(i => new object[] { i });

    /// <summary>The fixture's shape for what the tray would do.</summary>
    private static JsonObject Shape(LocalCommand? c) => c switch
    {
        null => new JsonObject { ["action"] = "none" },
        { Kind: LocalKind.Battery } => new JsonObject { ["action"] = "battery" },
        { Kind: LocalKind.Brief } => new JsonObject { ["action"] = "brief" },
        { Kind: LocalKind.Settings } => new JsonObject { ["action"] = "settings" },
        { Kind: LocalKind.Timer } => new JsonObject { ["action"] = "timer", ["seconds"] = c.Seconds, ["label"] = c.Label },
        { Kind: LocalKind.Clock } => new JsonObject { ["action"] = c.Label },
        { Kind: LocalKind.Calc } => new JsonObject { ["action"] = "calc", ["expr"] = c.Expr },
        _ => throw new InvalidOperationException("no fixture shape for " + c.Kind),
    };

    private static JsonNode Expected(JsonNode fixture) =>
        fixture["except"]?["windows"]?["expect"] ?? fixture["expect"]!;

    [Theory]
    [MemberData(nameof(Phrases))]
    public void The_tray_parses_each_phrase_as_the_fixture_says(int i)
    {
        var fixture = Cases[i]!;
        var phrase = fixture["phrase"]!.GetValue<string>();
        var got = Shape(LocalCommands.Parse(phrase));
        Assert.True(JsonNode.DeepEquals(Expected(fixture), got), $"'{phrase}': got {got.ToJsonString()}, wanted {Expected(fixture).ToJsonString()}");
    }

    [Fact]
    public void Every_exception_says_why()
    {
        foreach (var fixture in Cases)
            foreach (var (platform, ex) in fixture!["except"]?.AsObject() ?? [])
                Assert.False(string.IsNullOrWhiteSpace(ex!["reason"]?.GetValue<string>()),
                    $"'{fixture["phrase"]}' has a {platform} exception with no reason");
    }

    [Fact]
    public void A_switch_that_is_off_sends_the_phrase_to_the_model()
    {
        var checkedOne = 0;
        foreach (var fixture in Cases)
        {
            var sw = fixture!["switch"]?.GetValue<string>();
            if (sw is null || Expected(fixture)["action"]!.GetValue<string>() == "none")
                continue;
            var cmd = LocalCommands.Parse(fixture["phrase"]!.GetValue<string>())!;
            Assert.Equal(sw, LocalCommands.Switch(cmd));
            Assert.Equal(LocalGate.Model, LocalCommands.Gate(cmd, false, name => name != sw));
            Assert.Equal(LocalGate.Run, LocalCommands.Gate(cmd, false, _ => true));
            checkedOne++;
        }
        Assert.True(checkedOne > 10);
    }

    [Fact]
    public void Panic_stops_every_local_answer_even_with_the_switch_on()
    {
        foreach (var phrase in new[] { "what time is it", "2+2", "battery", "timer 5 min", "wifi settings", "catch me up" })
            Assert.Equal(LocalGate.Stopped, LocalCommands.Gate(LocalCommands.Parse(phrase)!, true, _ => true));
    }

    [Fact]
    public void Private_mode_changes_nothing_because_no_local_answer_sends_anything()
    {
        // Gate takes no private-mode input on purpose: the Linux path answers locally in private mode too.
        var cmd = LocalCommands.Parse("what time is it")!;
        Assert.Equal(LocalGate.Run, LocalCommands.Gate(cmd, false, _ => true));
    }

    [Theory]
    [InlineData("2+2", "2+2 = 4")]
    [InlineData("what is 12 * 7", "12 * 7 = 84")]
    [InlineData("15% of 80", "15/100*80 = 12")]
    [InlineData("how much is (3 + 4) x 2", "(3 + 4) * 2 = 14")]
    [InlineData("10 - 3", "10 - 3 = 7")]
    [InlineData("2 ^ 10", "2 ^ 10 = 1024")]
    [InlineData("10 / 4", "10 / 4 = 2.5")]
    [InlineData("1 / 3", "1 / 3 = 0.3333333333")]
    public void Sums_are_worked_out_here(string q, string answer) =>
        Assert.Equal(answer, LocalCommands.CalcAnswer(LocalCommands.Parse(q)!));

    [Theory]
    [InlineData("1 / 0")]
    [InlineData("(2 + 3")]
    [InlineData("2 + + ")]
    public void A_sum_with_no_value_goes_to_the_model(string q) => Assert.Null(LocalCommands.Parse(q));

    [Fact]
    public void The_time_and_date_follow_the_pcs_habits()
    {
        var at = new DateTime(2026, 12, 22, 14, 5, 0);
        var time = LocalCommands.Parse("what time is it")!;
        var date = LocalCommands.Parse("what's the date")!;
        var us = CultureInfo.GetCultureInfo("en-US");
        var gb = CultureInfo.GetCultureInfo("en-GB");
        Assert.Equal("It's 2:05 PM.", LocalCommands.ClockAnswer(time, at, us));
        Assert.Equal("It's 14:05.", LocalCommands.ClockAnswer(time, at, gb));
        Assert.Equal("Today is Tuesday, 22 December 2026.", LocalCommands.ClockAnswer(date, at, gb));
    }

    [Fact]
    public void The_command_line_mode_answers_stops_or_declines()
    {
        var at = new DateTime(2026, 12, 22, 14, 5, 0);
        var gb = CultureInfo.GetCultureInfo("en-GB");
        Assert.Equal((0, "It's 14:05."), LocalCommands.Try("what time is it", false, _ => true, at, gb));
        Assert.Equal((0, "12 * 7 = 84"), LocalCommands.Try("what is 12 * 7", false, _ => true, at, gb));
        Assert.Equal(1, LocalCommands.Try("what time is it", false, name => name != "instant-answers", at, gb).Exit);
        Assert.Equal(4, LocalCommands.Try("what time is it", true, _ => true, at, gb).Exit);
        Assert.Equal(1, LocalCommands.Try("what is the capital of France", false, _ => true, at, gb).Exit);
        // Effects are never run from here.
        Assert.Equal(3, LocalCommands.Try("timer 5 min", false, _ => true, at, gb).Exit);
        Assert.Equal(3, LocalCommands.Try("wifi settings", false, _ => true, at, gb).Exit);
    }
}
