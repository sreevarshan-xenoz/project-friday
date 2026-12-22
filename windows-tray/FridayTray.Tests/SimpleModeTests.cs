using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class SimpleModeTests
{
    private static Dictionary<string, string> Env(string text) => EnvFile.Parse(text);

    // The daemon reads the switches the tray writes live from friday.env (features::on on Windows), as one
    // FRIDAY_FEATURES_OFF line of comma-separated names: the shape the Rust reader's tests use.
    [Fact]
    public void Simple_mode_writes_the_daemon_read_switches_as_one_comma_separated_line()
    {
        var applied = SimpleMode.Apply("OTHER=1\n", plainLanguageFlag: false, existingSavedText: null);
        var lines = applied.EnvText.Split('\n').Where(l => l.StartsWith("FRIDAY_FEATURES_OFF=", StringComparison.Ordinal)).ToList();
        var line = Assert.Single(lines);
        var names = line["FRIDAY_FEATURES_OFF=".Length..].Split(',');
        Assert.Contains("ask-timings", names);
        Assert.Contains("trace", names);
        Assert.Contains("OTHER=1", applied.EnvText);
        // Turned off again, the daemon-read switch comes back (the line may go entirely).
        var restored = SimpleMode.Restore(applied.EnvText, applied.PlainLanguageFlag, applied.SavedText);
        Assert.True(AppSettings.FeatureOn(EnvFile.Parse(restored.EnvText), "ask-timings"));
    }

    [Fact]
    public void Off_switches_are_real_and_never_touch_safety_switches()
    {
        var all = AppSettings.Features.Select(f => f.Name).ToHashSet(StringComparer.Ordinal);
        Assert.All(SimpleMode.OffSwitches, s => Assert.Contains(s, all));
        Assert.DoesNotContain("simple-mode", SimpleMode.OffSwitches);

        string[] safetySwitches =
        [
            "agent-firewall",
            "standing-reversible",
            "screen-secret-check",
            "blank-secret-fields",
            "sensitive-warn",
            "mask-history",
            "clipboard-expiry",
            "log-chain",
            "risk-table",
            "offline-proof",
            "backup",
            "undo-file-writes",
            "action-check",
            "ui-recovery",
            "stale-plan-guard",
            "update-rollback",
            "free-tiers",
            "free-tiers-everywhere",
            "monthly-limit",
        ];
        foreach (var safety in safetySwitches)
            Assert.DoesNotContain(safety, SimpleMode.OffSwitches);
    }

    [Fact]
    public void Simple_mode_starts_off_until_flagged()
    {
        Assert.False(SimpleMode.IsOn(Env(""), flagExists: false));
        Assert.True(SimpleMode.IsOn(Env(""), flagExists: true));
        Assert.False(SimpleMode.IsOn(Env("FRIDAY_FEATURES_OFF=simple-mode\n"), flagExists: true));
    }

    [Fact]
    public void Apply_turns_on_plain_language_and_turns_off_only_listed_switches()
    {
        var initialEnv = "FRIDAY_PRIVATE=1\nFRIDAY_AUTONOMY=ask-all\nGROQ_API_KEY=example-placeholder-key\n";
        var applied = SimpleMode.Apply(initialEnv, plainLanguageFlag: false, existingSavedText: null);

        Assert.True(applied.PlainLanguageFlag);
        Assert.NotNull(applied.SavedText);
        Assert.Contains(SimpleMode.PlainLanguageSwitch, applied.Changed);

        var env = Env(applied.EnvText);
        Assert.Equal("1", env["FRIDAY_PRIVATE"]);
        Assert.Equal("ask-all", env["FRIDAY_AUTONOMY"]);
        Assert.Equal("example-placeholder-key", env["GROQ_API_KEY"]);
        Assert.True(AppSettings.FeatureOn(env, SimpleMode.PlainLanguageSwitch));
        Assert.True(AppSettings.FeatureOn(env, "agent-firewall"));
        Assert.True(AppSettings.FeatureOn(env, "standing-reversible"));
        Assert.True(AppSettings.FeatureOn(env, "mentions"));

        foreach (var s in SimpleMode.OffSwitches)
        {
            Assert.False(AppSettings.FeatureOn(env, s));
            Assert.Contains(s, applied.Changed);
        }
    }

    [Fact]
    public void Restore_puts_previous_values_back_and_keeps_hand_disabled_switches_off()
    {
        var initialEnv = "FRIDAY_FEATURES_OFF=mcp-tools,mentions\n";
        var applied = SimpleMode.Apply(initialEnv, plainLanguageFlag: false, existingSavedText: null);

        // mcp-tools was already off by hand, so it was not changed or recorded.
        Assert.DoesNotContain("mcp-tools", applied.Changed);
        Assert.DoesNotContain("mcp-tools=", applied.SavedText);
        Assert.Contains("missions", applied.Changed);

        var restored = SimpleMode.Restore(applied.EnvText, applied.PlainLanguageFlag, applied.SavedText);
        Assert.False(restored.PlainLanguageFlag);
        Assert.Null(restored.SavedText);

        var env = Env(restored.EnvText);
        Assert.False(AppSettings.FeatureOn(env, "mcp-tools"));
        Assert.False(AppSettings.FeatureOn(env, "mentions"));
        foreach (var s in SimpleMode.OffSwitches.Where(x => x != "mcp-tools"))
            Assert.True(AppSettings.FeatureOn(env, s));
    }

    [Fact]
    public void Restore_keeps_plain_language_on_if_it_was_already_on()
    {
        var applied = SimpleMode.Apply("", plainLanguageFlag: true, existingSavedText: null);
        Assert.DoesNotContain(SimpleMode.PlainLanguageSwitch, applied.Changed);

        var restored = SimpleMode.Restore(applied.EnvText, applied.PlainLanguageFlag, applied.SavedText);
        Assert.True(restored.PlainLanguageFlag);
        Assert.Null(restored.SavedText);
    }

    [Fact]
    public void Restore_puts_plain_language_back_in_features_off_if_it_was_disabled_there()
    {
        var applied = SimpleMode.Apply("FRIDAY_FEATURES_OFF=plain-language\n", plainLanguageFlag: false, existingSavedText: null);
        Assert.True(applied.PlainLanguageFlag);
        Assert.True(AppSettings.FeatureOn(Env(applied.EnvText), SimpleMode.PlainLanguageSwitch));

        var restored = SimpleMode.Restore(applied.EnvText, applied.PlainLanguageFlag, applied.SavedText);
        Assert.False(restored.PlainLanguageFlag);
        Assert.False(AppSettings.FeatureOn(Env(restored.EnvText), SimpleMode.PlainLanguageSwitch));
    }

    [Fact]
    public void Apply_twice_is_idempotent_and_does_not_overwrite_saved_values()
    {
        var first = SimpleMode.Apply("FRIDAY_FEATURES_OFF=mcp-tools\n", plainLanguageFlag: false, existingSavedText: null);
        var second = SimpleMode.Apply(first.EnvText, first.PlainLanguageFlag, first.SavedText);

        Assert.Equal(first.SavedText, second.SavedText);
        Assert.Equal(first.Changed, second.Changed);
        Assert.DoesNotContain("mcp-tools", second.Changed);

        var restored = SimpleMode.Restore(second.EnvText, second.PlainLanguageFlag, second.SavedText);
        Assert.False(AppSettings.FeatureOn(Env(restored.EnvText), "mcp-tools"));
        Assert.True(AppSettings.FeatureOn(Env(restored.EnvText), "missions"));
    }
}
