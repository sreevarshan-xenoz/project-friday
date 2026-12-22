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

    /// <summary>The decimal mark the case is for: a dot unless the fixture says the computer uses a comma.</summary>
    private static string Mark(JsonNode fixture) => fixture["locale"]?.GetValue<string>() == "comma" ? "," : ".";

    private static JsonNode Expected(JsonNode fixture) =>
        fixture["except"]?["windows"]?["expect"] ?? fixture["expect"]!;

    [Theory]
    [MemberData(nameof(Phrases))]
    public void The_tray_parses_each_phrase_as_the_fixture_says(int i)
    {
        var fixture = Cases[i]!;
        var phrase = fixture["phrase"]!.GetValue<string>();
        var got = Shape(LocalCommands.Parse(phrase, Mark(fixture)));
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
            var cmd = LocalCommands.Parse(fixture["phrase"]!.GetValue<string>(), Mark(fixture))!;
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
        Assert.Equal(answer, LocalCommands.CalcAnswer(LocalCommands.Parse(q, ".")!, CultureInfo.InvariantCulture));

    [Theory]
    [InlineData("1 / 0")]
    [InlineData("(2 + 3")]
    [InlineData("2 + + ")]
    public void A_sum_with_no_value_goes_to_the_model(string q) => Assert.Null(LocalCommands.Parse(q, "."));

    [Fact]
    public void The_time_and_date_follow_the_pcs_own_formats()
    {
        var at = new DateTime(2026, 12, 22, 14, 5, 0);
        var time = LocalCommands.Parse("what time is it")!;
        var date = LocalCommands.Parse("what's the date")!;
        var us = LocalCommands.ClockAnswer(time, at, CultureInfo.GetCultureInfo("en-US")).Replace('\u202f', ' ');
        var gb = LocalCommands.ClockAnswer(time, at, CultureInfo.GetCultureInfo("en-GB"));
        Assert.Equal("It's 2:05 PM.", us);
        Assert.Equal("It's 14:05.", gb);
        var day = LocalCommands.ClockAnswer(date, at, CultureInfo.GetCultureInfo("en-GB"));
        Assert.StartsWith("Today is ", day);
        Assert.Contains("2026", day);
        Assert.Contains("22", day);
    }

    [Theory]
    [InlineData("-2 ^ 2", "-2 ^ 2 = -4")]
    [InlineData("2 ^ 3 ^ 2", "2 ^ 3 ^ 2 = 512")]
    [InlineData("(-2) ^ 2", "(-2) ^ 2 = 4")]
    [InlineData("+5 + 2", "+5 + 2 = 7")]
    [InlineData("10000000000 + 1", "10000000000 + 1 = 10000000001")]
    [InlineData("-1 * 0", "-1 * 0 = 0")]
    [InlineData("1,000 + 5", "1000 + 5 = 1005")]
    [InlineData("1,00,000 + 50,000", "100000 + 50000 = 150000")]
    public void Arithmetic_reads_signs_powers_and_big_numbers_like_qalc(string q, string answer) =>
        Assert.Equal(answer, LocalCommands.CalcAnswer(LocalCommands.Parse(q, ".")!, CultureInfo.InvariantCulture));

    [Theory]
    [InlineData("1,5 + 2,5")]
    [InlineData("10,5% of 200")]
    [InlineData("12,34 + 1")]
    [InlineData("1,00 + 2")]
    [InlineData("(((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((1))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))) + 1")]
    [InlineData("99999999999999999999 + 1")]
    [InlineData("1 / 3000000000000")]
    public void With_a_dot_mark_a_comma_outside_valid_groups_or_a_result_not_shown_honestly_goes_to_the_model(string q) =>
        Assert.Null(LocalCommands.Parse(q, "."));

    [Fact]
    public void Only_a_plain_ask_with_nothing_attached_is_answered_locally()
    {
        Assert.True(LocalCommands.NothingAttached(true, false, false, false, false));
        Assert.False(LocalCommands.NothingAttached(false, false, false, false, false)); // a selection or screen ask
        Assert.False(LocalCommands.NothingAttached(true, true, false, false, false));   // window or selected text
        Assert.False(LocalCommands.NothingAttached(true, false, true, false, false));   // a file in the ask box
        Assert.False(LocalCommands.NothingAttached(true, false, false, true, false));   // dropped text
        Assert.False(LocalCommands.NothingAttached(true, false, false, false, true));   // a dropped file
    }

    [Fact]
    public void The_command_line_mode_obeys_the_panic_marker_and_the_switch_in_the_users_own_folders()
    {
        var root = Path.Combine(Path.GetTempPath(), "friday-local-" + Guid.NewGuid().ToString("N"));
        var paths = new Paths(Path.Combine(root, "local"), Path.Combine(root, "roaming"));
        var at = new DateTime(2026, 12, 22, 14, 5, 0);
        var gb = CultureInfo.GetCultureInfo("en-GB");
        try
        {
            Directory.CreateDirectory(paths.StateDir);
            Directory.CreateDirectory(paths.ConfigDir);
            Assert.Equal((0, "It's 14:05."), LocalCommands.TryFor(paths, "what time is it", at, gb));

            File.WriteAllText(paths.EnvFile, "FRIDAY_FEATURES_OFF=instant-answers\n");
            Assert.Equal(1, LocalCommands.TryFor(paths, "what time is it", at, gb).Exit);
            Assert.Equal(1, LocalCommands.TryFor(paths, "2+2", at, gb).Exit);
            // The brief has its own switch: this one does not touch battery or a timer.
            Assert.Equal(3, LocalCommands.TryFor(paths, "timer 5 min", at, gb).Exit);

            File.Delete(paths.EnvFile);
            File.WriteAllText(PanicSwitch.Marker(paths), "");
            Assert.Equal(4, LocalCommands.TryFor(paths, "what time is it", at, gb).Exit);
            Assert.Equal(4, LocalCommands.TryFor(paths, "timer 5 min", at, gb).Exit);
            Assert.Equal(1, LocalCommands.TryFor(paths, "what is the capital of France", at, gb).Exit);
        }
        finally
        {
            Directory.Delete(root, true);
        }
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

    [Theory]
    [InlineData("1,5 + 2,5")]
    [InlineData("1.000 + 500")]
    [InlineData("1,000 + 5")]
    [InlineData("1.5 + 2.25")]
    [InlineData("0.125 * 8")]
    [InlineData(".5 + 1")]
    public void With_a_comma_mark_any_number_with_a_dot_or_comma_goes_to_the_model(string q) =>
        Assert.Null(LocalCommands.Parse(q, ","));

    [Theory]
    [InlineData("1.000 + 500", "1.000 + 500 = 501")]
    [InlineData("0.125 * 8", "0.125 * 8 = 1")]
    [InlineData(".500 + 1", ".500 + 1 = 1.5")]
    [InlineData("1,500 + 1", "1500 + 1 = 1501")]
    public void With_a_dot_mark_a_dot_is_a_decimal_point(string q, string answer) =>
        Assert.Equal(answer, LocalCommands.CalcAnswer(LocalCommands.Parse(q, ".")!, CultureInfo.InvariantCulture));

    [Fact]
    public void A_result_uses_the_computers_decimal_mark_and_no_grouping()
    {
        var cmd = LocalCommands.Parse("10 / 4", ",")!;
        Assert.Equal("10 / 4 = 2,5", LocalCommands.CalcAnswer(cmd, CultureInfo.GetCultureInfo("de-DE")));
        Assert.Equal("1234567 + 1 = 1234568", LocalCommands.CalcAnswer(LocalCommands.Parse("1234567 + 1", ".")!, CultureInfo.GetCultureInfo("en-US")));
    }

    [Fact]
    public void The_curly_apostrophe_works_in_sums_too() =>
        Assert.Equal("20/100*50", LocalCommands.Parse("what\u2019s 20% of 50?", ".")?.Expr);

    [Fact]
    public void An_unreadable_friday_env_turns_instant_answers_off_and_the_question_goes_to_the_model()
    {
        var root = Path.Combine(Path.GetTempPath(), "friday-local-" + Guid.NewGuid().ToString("N"));
        var paths = new Paths(Path.Combine(root, "local"), Path.Combine(root, "roaming"));
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(paths.EnvFile)!);
            // Held open and locked by another writer: reading it throws an IOException.
            using var held = new FileStream(paths.EnvFile, FileMode.Create, FileAccess.ReadWrite, FileShare.None);
            Assert.False(AppSettings.FeatureOn(LocalCommands.SafeEnv(paths), "instant-answers"));
            Assert.Equal(1, LocalCommands.TryFor(paths, "what time is it", new DateTime(2026, 12, 22, 14, 5, 0), CultureInfo.GetCultureInfo("en-GB")).Exit);
            Assert.Equal(1, LocalCommands.TryFor(paths, "what is 2 + 2", new DateTime(2026, 12, 22, 14, 5, 0), CultureInfo.GetCultureInfo("en-GB")).Exit);
        }
        finally
        {
            Directory.Delete(root, true);
        }
    }

    [Fact]
    public void A_missing_friday_env_leaves_instant_answers_on()
    {
        var root = Path.Combine(Path.GetTempPath(), "friday-local-" + Guid.NewGuid().ToString("N"));
        var paths = new Paths(Path.Combine(root, "local"), Path.Combine(root, "roaming"));
        Assert.True(AppSettings.FeatureOn(LocalCommands.SafeEnv(paths), "instant-answers"));
    }

    [Fact]
    public void Evaluate_stops_at_the_depth_limit_and_answers_just_under_it()
    {
        // Parse caps a question at 80 characters, so the limit is reached through Evaluate itself.
        string Nested(int n) => new string('(', n) + "1" + new string(')', n);
        Assert.Equal(1d, LocalCommands.Evaluate(Nested(60)));
        Assert.Null(LocalCommands.Evaluate(Nested(70)));
        Assert.Equal(1d, LocalCommands.Evaluate(new string('-', 60) + "1"));
        Assert.Null(LocalCommands.Evaluate(new string('-', 70) + "1"));
    }

    [Theory]
    [InlineData("0,500 + 1")]
    [InlineData("00,500 + 1")]
    [InlineData("0,50,000 + 1")]
    [InlineData("2026 - 11 - 22")]
    [InlineData("what is 2026 - 1 - 2")]
    public void A_group_starting_with_zero_and_a_date_like_subtraction_go_to_the_model(string q) =>
        Assert.Null(LocalCommands.Parse(q, "."));

    [Theory]
    [InlineData("1 + .5", "1 + .5 = 1.5")]
    [InlineData("1+.5", "1+.5 = 1.5")]
    [InlineData(".5 + .5", ".5 + .5 = 1")]
    [InlineData("2 * .5", "2 * .5 = 1")]
    [InlineData("0.500 + 1", "0.500 + 1 = 1.5")]
    [InlineData("1,234.567 + 1", "1234.567 + 1 = 1235.567")]
    public void A_leading_dot_is_a_decimal_after_an_operator_too(string q, string answer) =>
        Assert.Equal(answer, LocalCommands.CalcAnswer(LocalCommands.Parse(q, ".")!, CultureInfo.InvariantCulture));
}
