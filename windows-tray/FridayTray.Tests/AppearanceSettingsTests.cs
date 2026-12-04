using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class AppearanceSettingsTests
{
    private static Dictionary<string, string> Env(string text) => EnvFile.Parse(text);

    [Fact]
    public void Text_scale_steps_are_exactly_the_four()
    {
        Assert.Equal([100, 115, 130, 150], AppSettings.TextScaleSteps);
    }

    [Theory]
    [InlineData(100, 100)]
    [InlineData(115, 115)]
    [InlineData(130, 130)]
    [InlineData(150, 150)]
    [InlineData(0, 100)]
    [InlineData(-50, 100)]
    [InlineData(99, 100)]
    [InlineData(110, 100)]
    [InlineData(120, 100)]
    [InlineData(160, 100)]
    [InlineData(200, 100)]
    public void Text_scale_normalizes_valid_steps_and_falls_back_to_100(int input, int expected)
    {
        Assert.Equal(expected, AppSettings.NormalizeTextScale(input));
    }

    [Theory]
    [InlineData(null, 100)]
    [InlineData("", 100)]
    [InlineData("  ", 100)]
    [InlineData("abc", 100)]
    [InlineData("115%", 100)]
    [InlineData("125", 100)]
    [InlineData("100", 100)]
    [InlineData(" 115 ", 115)]
    [InlineData("130", 130)]
    [InlineData("150", 150)]
    public void Text_scale_parses_strings_and_falls_back_to_100(string? raw, int expected)
    {
        Assert.Equal(expected, AppSettings.TextScalePercent(raw));
    }

    [Fact]
    public void Text_scale_reads_env_and_writes_only_non_default()
    {
        Assert.Equal(100, AppSettings.TextScalePercent(Env("")));
        Assert.Equal(130, AppSettings.TextScalePercent(Env("FRIDAY_TEXT_SCALE=130")));
        Assert.Equal(100, AppSettings.TextScalePercent(Env("FRIDAY_TEXT_SCALE=140")));

        var baseEnv = "OPENAI_API_KEY=sk-test\n";
        Assert.Equal(baseEnv, AppSettings.WithTextScale(baseEnv, 100));
        var scaled = AppSettings.WithTextScale(baseEnv, 130);
        Assert.Equal("OPENAI_API_KEY=sk-test\nFRIDAY_TEXT_SCALE=130\n", scaled);
        Assert.Equal(baseEnv, AppSettings.WithTextScale(scaled, 100));
        Assert.Equal(baseEnv, AppSettings.WithTextScale(scaled, 140));
    }

    [Fact]
    public void Text_scale_factor_and_font_size_scaling_match_steps()
    {
        Assert.Equal(1.0, AppSettings.TextScaleFactor(100));
        Assert.Equal(1.15, AppSettings.TextScaleFactor(115));
        Assert.Equal(1.3, AppSettings.TextScaleFactor(130));
        Assert.Equal(1.5, AppSettings.TextScaleFactor(150));
        Assert.Equal(1.0, AppSettings.TextScaleFactor(999));

        Assert.Equal(14.0, AppSettings.ScaleFontSize(14.0, 100));
        Assert.Equal(16.1, AppSettings.ScaleFontSize(14.0, 115));
        Assert.Equal(18.2, AppSettings.ScaleFontSize(14.0, 130));
        Assert.Equal(21.0, AppSettings.ScaleFontSize(14.0, 150));
        Assert.Equal(14.0, AppSettings.ScaleFontSize(14.0, 42));
    }

    [Fact]
    public void High_contrast_follow_defaults_on_and_writes_only_when_off()
    {
        Assert.True(AppSettings.HighContrastFollowOn(Env("")));
        Assert.True(AppSettings.HighContrastFollowOn(Env("FRIDAY_HIGH_CONTRAST=1")));
        Assert.False(AppSettings.HighContrastFollowOn(Env("FRIDAY_HIGH_CONTRAST=0")));
        Assert.False(AppSettings.HighContrastFollowOn(Env("FRIDAY_HIGH_CONTRAST=false")));

        var baseEnv = "OPENAI_API_KEY=sk-test\n";
        Assert.Equal(baseEnv, AppSettings.WithHighContrastFollow(baseEnv, true));
        var off = AppSettings.WithHighContrastFollow(baseEnv, false);
        Assert.Equal("OPENAI_API_KEY=sk-test\nFRIDAY_HIGH_CONTRAST=0\n", off);
        Assert.Equal(baseEnv, AppSettings.WithHighContrastFollow(off, true));
    }

    [Fact]
    public void Theme_decision_switches_to_system_high_contrast_only_when_flag_and_follow_are_on()
    {
        Assert.Equal(new ThemeDecision(ThemeKind.Palette, "core"),
            AppSettings.ResolveTheme("core", systemHighContrast: false, followHighContrast: true));
        Assert.Equal(new ThemeDecision(ThemeKind.Palette, "ember"),
            AppSettings.ResolveTheme("ember", systemHighContrast: false, followHighContrast: true));
        Assert.Equal(new ThemeDecision(ThemeKind.Palette, "core"),
            AppSettings.ResolveTheme("unknown", systemHighContrast: false, followHighContrast: true));

        Assert.Equal(new ThemeDecision(ThemeKind.SystemHighContrast, "high-contrast"),
            AppSettings.ResolveTheme("ember", systemHighContrast: true, followHighContrast: true));
        Assert.Equal(new ThemeDecision(ThemeKind.Palette, "ember"),
            AppSettings.ResolveTheme("ember", systemHighContrast: true, followHighContrast: false));

        Assert.Equal(new ThemeDecision(ThemeKind.SystemHighContrast, "high-contrast"),
            AppSettings.ResolveTheme(Env("FRIDAY_PALETTE=frost"), systemHighContrast: true));
        Assert.Equal(new ThemeDecision(ThemeKind.Palette, "frost"),
            AppSettings.ResolveTheme(Env("FRIDAY_PALETTE=frost\nFRIDAY_HIGH_CONTRAST=0"), systemHighContrast: true));
    }
}
