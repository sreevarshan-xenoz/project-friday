using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class AskTraceTests
{
    [Fact]
    public void Switch_and_ctl_args_match_friday_ctl_trace()
    {
        Assert.Equal("trace", AskTrace.SwitchName);
        Assert.Equal(["trace"], AskTrace.CtlArgs);
        var entry = Assert.Single(AppSettings.Features, f => f.Name == AskTrace.SwitchName);
        Assert.False(string.IsNullOrWhiteSpace(entry.What));
        Assert.True(AppSettings.FeatureOn(new Dictionary<string, string>(), AskTrace.SwitchName));

        var off = AppSettings.WithFeature("", AskTrace.SwitchName, false);
        Assert.False(AppSettings.FeatureOn(EnvFile.Parse(off), AskTrace.SwitchName));
        var back = AppSettings.WithFeature(off, AskTrace.SwitchName, true);
        Assert.True(AppSettings.FeatureOn(EnvFile.Parse(back), AskTrace.SwitchName));
    }

    [Fact]
    public void Valid_trace_is_marked_copyable_with_normalized_line_endings()
    {
        const string sample = """
            Ask: goal-42
            Time asked: 2026-12-05T01:00:00Z
            Where: online
            Provider: opencode
            Model: kimi-k2-free
            Endpoint host: opencode.ai
            Request size: 1420 bytes
            Response size: 512 bytes
            Screen context: no
            Selection context: yes
            Retries/fallbacks: none
            Stage timings:
              context: 18 ms
              model first byte: 410 ms
              model done: 1620 ms

            """;

        var result = AskTrace.Interpret(ok: true, sample);
        Assert.True(result.CanCopy);
        Assert.Contains("Ask: goal-42", result.TraceText);
        Assert.Contains("Endpoint host: opencode.ai", result.TraceText);
        Assert.Contains("model done: 1620 ms", result.TraceText);
        Assert.False(result.TraceText.EndsWith('\n') || result.TraceText.EndsWith('\r'));
        Assert.Equal("Copied last ask trace to clipboard.", result.Message);
    }

    [Theory]
    [InlineData("No asks recorded yet.\n", "No asks recorded yet.")]
    [InlineData("a private ask: nothing about it is kept\n", "a private ask: nothing about it is kept")]
    [InlineData("Ask traces are turned off (friday feature trace on).\n", "Ask traces are turned off (friday feature trace on).")]
    public void Status_replies_are_not_copied_and_keep_their_message(string output, string expectedMessage)
    {
        var result = AskTrace.Interpret(ok: true, output);
        Assert.False(result.CanCopy);
        Assert.Equal("", result.TraceText);
        Assert.Equal(expectedMessage, result.Message);
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("   \n  ")]
    public void Empty_output_on_success_never_copies(string? output)
    {
        var result = AskTrace.Interpret(ok: true, output);
        Assert.False(result.CanCopy);
        Assert.Equal("", result.TraceText);
        Assert.False(string.IsNullOrWhiteSpace(result.Message));
    }

    [Fact]
    public void Failed_ctl_call_returns_error_and_never_copies()
    {
        var withErr = AskTrace.Interpret(ok: false, "cannot reach daemon: could not start friday-ctl\n");
        Assert.False(withErr.CanCopy);
        Assert.Equal("", withErr.TraceText);
        Assert.Equal("cannot reach daemon: could not start friday-ctl", withErr.Message);

        var emptyErr = AskTrace.Interpret(ok: false, "  ");
        Assert.False(emptyErr.CanCopy);
        Assert.Equal("", emptyErr.TraceText);
        Assert.Equal("Could not read the last ask trace.", emptyErr.Message);
    }
}
