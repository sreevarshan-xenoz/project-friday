using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class FreeTrainingTests : IDisposable
{
    private readonly string _root = Path.Combine(Path.GetTempPath(), "friday-freetraining-" + Guid.NewGuid().ToString("N"));

    public void Dispose()
    {
        if (Directory.Exists(_root))
            Directory.Delete(_root, recursive: true);
    }

    [Fact]
    public void ParseStatus_recognizes_unset_yes_and_no_from_ctl_output()
    {
        var unsetOut = "Free models may train: unset (not asked yet; using named free models only).\n" + FreeTraining.Disclaimer;
        var yesOut = "Free models may train: yes (Kilo router and fast keyless free models are first).\r\n" + FreeTraining.Disclaimer;
        var noOut = "Free models may train: no (using named free models only).\n" + FreeTraining.Disclaimer;

        Assert.Equal(FreeTrainingChoice.Unset, FreeTraining.ParseStatus(unsetOut));
        Assert.Equal(FreeTrainingChoice.Yes, FreeTraining.ParseStatus(yesOut));
        Assert.Equal(FreeTrainingChoice.No, FreeTraining.ParseStatus(noOut));
        Assert.Equal(FreeTrainingChoice.Yes, FreeTraining.ParseStatus("  free models may train: YES  "));
    }

    [Fact]
    public void ParseStatus_returns_null_on_empty_or_unrecognized_output()
    {
        Assert.Null(FreeTraining.ParseStatus(null));
        Assert.Null(FreeTraining.ParseStatus(""));
        Assert.Null(FreeTraining.ParseStatus("   \n  "));
        Assert.Null(FreeTraining.ParseStatus("cannot reach daemon"));
        Assert.Null(FreeTraining.ParseStatus("Free models may train: maybe"));

        Assert.Equal(FreeTrainingChoice.No, FreeTraining.ParseStatusOrDefault(ok: false, "Free models may train: yes", FreeTrainingChoice.No));
        Assert.Equal(FreeTrainingChoice.Unset, FreeTraining.ParseStatusOrDefault(ok: true, "oops", FreeTrainingChoice.Unset));
        Assert.Equal(FreeTrainingChoice.Yes, FreeTraining.ParseStatusOrDefault(ok: true, "Free models may train: yes"));
    }

    [Fact]
    public void ShouldShowPrompt_only_when_unset_and_not_dismissed()
    {
        Assert.True(FreeTraining.ShouldShowPrompt(FreeTrainingChoice.Unset));
        Assert.False(FreeTraining.ShouldShowPrompt(FreeTrainingChoice.Unset, dismissedForNow: true));
        Assert.False(FreeTraining.ShouldShowPrompt(FreeTrainingChoice.Yes));
        Assert.False(FreeTraining.ShouldShowPrompt(FreeTrainingChoice.No));
        Assert.False(FreeTraining.ShouldShowPrompt(FreeTrainingChoice.Yes, dismissedForNow: false));
        Assert.False(FreeTraining.ShouldShowPrompt(FreeTrainingChoice.No, dismissedForNow: false));
    }

    [Fact]
    public void CtlArgsFor_maps_buttons_and_toggle_to_friday_ctl_commands()
    {
        Assert.Equal(["free-models-train", "yes"], FreeTraining.CtlArgsFor(FreeTrainingPromptButton.Yes)!);
        Assert.Equal(["free-models-train", "no"], FreeTraining.CtlArgsFor(FreeTrainingPromptButton.No)!);
        Assert.Null(FreeTraining.CtlArgsFor(FreeTrainingPromptButton.DecideLater));

        Assert.Equal(["free-models-train", "yes"], FreeTraining.CtlArgsFor(allow: true));
        Assert.Equal(["free-models-train", "no"], FreeTraining.CtlArgsFor(allow: false));
    }

    [Fact]
    public void ReadLocal_matches_tri_state_and_features_off_override()
    {
        var paths = new Paths(Path.Combine(_root, "local"), Path.Combine(_root, "roaming"));
        Directory.CreateDirectory(paths.ConfigDir);

        Assert.Equal(FreeTrainingChoice.Unset, FreeTraining.ReadLocal(paths));

        File.WriteAllText(Path.Combine(paths.ConfigDir, FreeTraining.AskedMarkerName), "");
        Assert.Equal(FreeTrainingChoice.No, FreeTraining.ReadLocal(paths));

        File.WriteAllText(Path.Combine(paths.ConfigDir, FreeTraining.SwitchName), "");
        Assert.Equal(FreeTrainingChoice.Yes, FreeTraining.ReadLocal(paths));

        var envOff = new Dictionary<string, string> { [AppSettings.FeaturesOff] = FreeTraining.SwitchName };
        Assert.Equal(FreeTrainingChoice.No, FreeTraining.ReadLocal(paths, envOff));

        File.WriteAllText(Path.Combine(paths.ConfigDir, "features-off"), FreeTraining.SwitchName + "\n");
        Assert.Equal(FreeTrainingChoice.No, FreeTraining.ReadLocal(paths));
    }

    [Fact]
    public void Labels_disclaimer_and_switch_registration_match_expected_text()
    {
        Assert.Equal(
            "Free model providers may log your prompts and use them to improve their services. FRIDAY sends them only what you type, never when private mode is on. You can change this any time in Settings.",
            FreeTraining.Disclaimer);
        Assert.Equal("Yes (fast)", FreeTraining.YesButtonLabel);
        Assert.Equal("No (slower, named free models only)", FreeTraining.NoButtonLabel);
        Assert.Equal("Decide later", FreeTraining.DecideLaterButtonLabel);

        Assert.False(FreeTraining.IsAllowed(FreeTrainingChoice.Unset));
        Assert.False(FreeTraining.IsAllowed(FreeTrainingChoice.No));
        Assert.True(FreeTraining.IsAllowed(FreeTrainingChoice.Yes));

        Assert.Contains("Yes", FreeTraining.DescribeState(FreeTrainingChoice.Yes));
        Assert.Contains("No", FreeTraining.DescribeState(FreeTrainingChoice.No));
        Assert.Contains("Not decided", FreeTraining.DescribeState(FreeTrainingChoice.Unset));

        var entry = Assert.Single(AppSettings.Features, f => f.Name == FreeTraining.SwitchName);
        Assert.False(string.IsNullOrWhiteSpace(entry.What));
    }
}
