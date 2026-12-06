using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class QuietPresetTests
{
    private static Dictionary<string, string> Env(string text) => EnvFile.Parse(text);

    [Fact]
    public void Off_switches_are_real_rows_and_no_safety_switch()
    {
        var all = AppSettings.Features.Select(f => f.Name).ToHashSet(StringComparer.Ordinal);
        Assert.All(QuietPreset.OffSwitches, s => Assert.Contains(s, all));
        foreach (var s in new[] { "agent-firewall", "standing-reversible", "action-check", "screen-secret-check", "quiet-preset" })
            Assert.DoesNotContain(s, QuietPreset.OffSwitches);
    }

    [Fact]
    public void Apply_then_restore_puts_back_only_what_it_turned_off()
    {
        var start = "FRIDAY_FEATURES_OFF=suggestions\n";
        var (on, saved) = QuietPreset.Apply(start, null);
        var env = Env(on);
        Assert.All(QuietPreset.OffSwitches, s => Assert.False(AppSettings.FeatureOn(env, s)));
        Assert.DoesNotContain("suggestions", saved);

        var back = Env(QuietPreset.Restore(on, saved));
        Assert.False(AppSettings.FeatureOn(back, "suggestions"));
        Assert.True(AppSettings.FeatureOn(back, "starter-chips"));
        Assert.True(AppSettings.FeatureOn(back, "state-sounds"));
    }

    [Fact]
    public void Apply_twice_keeps_the_first_saved_list()
    {
        var (on, saved) = QuietPreset.Apply("", null);
        var (_, again) = QuietPreset.Apply(on, saved);
        Assert.Equal(saved, again);
    }
}
