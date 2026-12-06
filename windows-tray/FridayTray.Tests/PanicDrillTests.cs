using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class PanicDrillTests
{
    [Fact]
    public void Switch_is_on_by_default_and_can_be_disabled()
    {
        Assert.Contains(AppSettings.Features, f => f.Name == PanicDrill.Feature);
        Assert.True(PanicDrill.Enabled(EnvFile.Parse("")));

        var off = AppSettings.WithFeature("", PanicDrill.Feature, false);
        Assert.False(PanicDrill.Enabled(EnvFile.Parse(off)));
        Assert.True(PanicDrill.Enabled(EnvFile.Parse(AppSettings.WithFeature(off, PanicDrill.Feature, true))));
    }

    [Fact]
    public void Ctl_arguments_invoke_panic_drill_json()
    {
        Assert.Equal(["panic", "drill", "--json"], PanicDrill.CtlArgs);
    }

    [Fact]
    public void Valid_reachable_json_parses_and_formats_summary_and_verdict()
    {
        const string json = """
        {
          "ok": true,
          "verdict": "the kill switch would reach everything it should",
          "targets": [
            {"kind":"daemon","summary":"daemon: would stop","ok":true},
            {"kind":"goals","summary":"goals: 1 would stop","ok":true},
            {"kind":"agent runs","summary":"agent runs: 2 would stop","ok":true},
            {"kind":"missions","summary":"missions: none running","ok":true},
            {"kind":"standing tasks","summary":"standing tasks: 1 would stop","ok":true},
            {"kind":"voice","summary":"voice: would stop listening","ok":true},
            {"kind":"desktop host","summary":"desktop host: reachable","ok":true}
          ]
        }
        """;

        var report = PanicDrill.Parse(json);
        Assert.NotNull(report);
        Assert.True(report.Ok);
        Assert.False(report.TurnedOff);
        Assert.Equal(7, report.Targets.Count);

        var (success, text) = PanicDrill.FormatOutcome(ctlOk: true, json, exitCode: 0);
        Assert.True(success);
        var lines = text.Split(Environment.NewLine);
        Assert.Equal(8, lines.Length);
        Assert.Equal("daemon: would stop", lines[0]);
        Assert.Equal("desktop host: reachable", lines[6]);
        Assert.Equal("the kill switch would reach everything it should", lines[7]);
    }

    [Fact]
    public void Unreachable_target_marks_outcome_unsuccessful()
    {
        const string json = """
        {
          "ok": false,
          "verdict": "could not reach daemon: daemon did not answer",
          "targets": [
            {"kind":"daemon","summary":"daemon: unreachable (daemon did not answer)","ok":false,"why":"daemon did not answer"}
          ]
        }
        """;

        var (success, text) = PanicDrill.FormatOutcome(ctlOk: false, json, exitCode: 1);
        Assert.False(success);
        Assert.Contains("daemon: unreachable (daemon did not answer)", text);
        Assert.Contains("could not reach daemon: daemon did not answer", text);
    }

    [Fact]
    public void Turned_off_report_formats_verdict_and_is_not_marked_success()
    {
        const string json = """
        {
          "ok": true,
          "turned_off": true,
          "verdict": "The panic drill is turned off (friday feature panic-drill on).",
          "targets": []
        }
        """;

        var (success, text) = PanicDrill.FormatOutcome(ctlOk: true, json, exitCode: 0);
        Assert.False(success);
        Assert.Contains("turned off", text);
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("   \n  ")]
    [InlineData("not json at all")]
    [InlineData("[]")]
    [InlineData("{}")]
    public void Empty_and_garbage_input_never_crash(string? input)
    {
        Assert.Null(PanicDrill.Parse(input));
        Assert.False(string.IsNullOrWhiteSpace(PanicDrill.Format(input)));

        var (success, text) = PanicDrill.FormatOutcome(ctlOk: false, input, exitCode: 1);
        Assert.False(success);
        Assert.False(string.IsNullOrWhiteSpace(text));
    }

    [Fact]
    public void Plain_text_fallback_preserves_ctl_error_message()
    {
        var (success, text) = PanicDrill.FormatOutcome(ctlOk: false, "cannot reach daemon: could not start friday-ctl\n", exitCode: -1);
        Assert.False(success);
        Assert.Equal("cannot reach daemon: could not start friday-ctl", text);
    }
}
