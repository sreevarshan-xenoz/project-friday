using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class AgentHeldTests
{
    [Fact]
    public void Held_steps_are_read_newest_first_and_only_the_newest_can_be_allowed()
    {
        var steps = AgentHeld.ParseHeld("""
            [{"ts":1700000100,"agent":"agy","folder":"C:\\w","command":"sudo apt install jq","why":"runs a command as another user","keys":false,"never":false},
             {"ts":1700000000,"agent":"Claude Code","folder":"C:\\w","command":"cat ~/.ssh/id_x","why":"touches keys","keys":true,"never":false}]
            """);
        Assert.Equal(2, steps.Count);
        Assert.Equal("agy", steps[0].Agent);
        Assert.True(steps[1].Keys);
        Assert.True(steps[0].CanAllow(0));
        Assert.False(steps[1].CanAllow(1));
    }

    [Fact]
    public void A_never_run_step_or_one_with_no_command_offers_no_allow()
    {
        var steps = AgentHeld.ParseHeld("""[{"ts":1,"agent":"a","command":"rm -rf /","why":"x","never":true},{"ts":2,"agent":"a","command":"","why":"edits"}]""");
        Assert.False(steps[0].CanAllow(0));
        Assert.False(steps[1].CanAllow(0));
    }

    [Theory]
    [InlineData("")]
    [InlineData("Nothing has been held lately.")]
    [InlineData("{\"a\":1}")]
    public void Anything_that_is_not_a_list_gives_no_steps(string text)
    {
        Assert.Empty(AgentHeld.ParseHeld(text));
    }

    [Fact]
    public void Rules_are_the_numbered_lines_of_the_list()
    {
        var rules = AgentHeld.ParseRules("1  sudo apt *\n2  git push origin main\n-  make deploy   (this project's .friday/agents-allow.list: edit that file)\n");
        Assert.Equal([new AllowRule(1, "sudo apt *"), new AllowRule(2, "git push origin main")], rules);
        Assert.Empty(AgentHeld.ParseRules("No allow rules. A step the agent firewall holds can be let through with friday agents allow --always."));
    }
}
