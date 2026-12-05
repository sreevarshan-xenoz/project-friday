using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class SetupCheckTests
{
    [Fact]
    public void Valid_json_is_parsed_and_formatted_one_line_per_item()
    {
        const string json = """
        [
          {"name":"daemon","status":"ok","ok":true,"hint":"Daemon is reachable."},
          {"name":"ai","status":"ok","ok":true,"hint":"a key is set: yes (Groq)."},
          {"name":"desktop","status":"not checked","ok":true,"hint":"not checked (no graphical session variables in this shell)."},
          {"name":"voice","status":"ok","ok":true,"hint":"voice is off."},
          {"name":"state","status":"needs attention","ok":false,"hint":"State folder is not writable."}
        ]
        """;

        var items = SetupCheck.Parse(json);
        Assert.Equal(5, items.Count);
        Assert.Equal("daemon", items[0].Name);
        Assert.True(items[0].Ok);
        Assert.Equal("not checked", items[2].Status);
        Assert.True(items[2].Ok);
        Assert.False(items[4].Ok);

        var formatted = SetupCheck.Format(json);
        var lines = formatted.Split(Environment.NewLine);
        Assert.Equal(5, lines.Length);
        Assert.Contains("daemon: ok - Daemon is reachable.", lines[0]);
        Assert.Contains("ai: ok - a key is set: yes (Groq).", lines[1]);
        Assert.Contains("desktop: not checked - not checked", lines[2]);
        Assert.Contains("voice: ok - voice is off.", lines[3]);
        Assert.Contains("state: needs attention - State folder is not writable.", lines[4]);
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("   \n  ")]
    [InlineData("not json at all")]
    [InlineData("{\"name\":\"daemon\"}")]
    [InlineData("[123, null, {}]")]
    public void Empty_and_garbage_input_never_crash(string? input)
    {
        var items = SetupCheck.Parse(input);
        Assert.Empty(items);
        var text = SetupCheck.Format(input);
        Assert.False(string.IsNullOrWhiteSpace(text));
    }

    [Fact]
    public void Partial_item_fields_fall_back_safely()
    {
        const string json = """[{"name":"daemon","ok":false}]""";
        var items = SetupCheck.Parse(json);
        Assert.Single(items);
        Assert.Equal("needs attention", items[0].Status);
        Assert.Equal("", items[0].Hint);
        Assert.Equal("daemon: needs attention", SetupCheck.Format(json));
    }
}
