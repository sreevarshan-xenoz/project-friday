using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class StagedUpdatePreflightTests
{
    private static StagedFileVersion[] AllMatching(string version) =>
    [
        new("friday-tray.dll", true, version + ".0"),
        new("FridayTray.Core.dll", true, version + ".0"),
        new("friday-windows-host.exe", true, version + ".0"),
        new("friday-daemon.exe", true, null),
        new("friday-ctl.exe", true, null),
    ];

    [Fact]
    public void Switch_defaults_on_and_turns_off_via_env_file_or_process_env()
    {
        var entry = Assert.Single(AppSettings.Features, f => f.Name == StagedUpdatePreflight.SwitchName);
        Assert.False(string.IsNullOrWhiteSpace(entry.What));
        Assert.DoesNotContain(StagedUpdatePreflight.SwitchName, SimpleMode.OffSwitches);

        var empty = new Dictionary<string, string>(StringComparer.Ordinal);
        Assert.True(StagedUpdatePreflight.IsEnabled(empty));

        var offInFile = EnvFile.Parse(AppSettings.WithFeature("", StagedUpdatePreflight.SwitchName, false));
        Assert.False(StagedUpdatePreflight.IsEnabled(offInFile));

        Assert.False(StagedUpdatePreflight.IsEnabled(empty, processFeaturesOff: "update-check, staged-update-check"));
        Assert.True(StagedUpdatePreflight.IsEnabled(empty, processFeaturesOff: "update-check"));

        var root = Path.Combine(Path.GetTempPath(), "friday-switch-" + Guid.NewGuid().ToString("N"));
        try
        {
            var paths = new Paths(Path.Combine(root, "local"), Path.Combine(root, "roaming"));
            Directory.CreateDirectory(paths.ConfigDir);
            Assert.True(StagedUpdatePreflight.IsEnabled(paths, _ => null));
            File.WriteAllText(paths.EnvFile, AppSettings.WithFeature("", StagedUpdatePreflight.SwitchName, false));
            Assert.False(StagedUpdatePreflight.IsEnabled(paths, _ => null));
        }
        finally
        {
            StagedUpdatePreflight.CleanupDirectory(root);
        }
    }

    [Fact]
    public void Paths_from_environment_honours_state_and_config_dir_overrides()
    {
        var defaults = Paths.FromEnvironment("/local", "/roaming", _ => null);
        Assert.Equal(Path.Combine("/local", "friday"), defaults.StateDir);
        Assert.Equal(Path.Combine("/roaming", "friday"), defaults.ConfigDir);

        var isolated = Paths.FromEnvironment("/local", "/roaming", k => k switch
        {
            Paths.StateDirVar => " /tmp/isolated-state ",
            Paths.ConfigDirVar => " /tmp/isolated-config ",
            _ => null,
        });
        Assert.Equal("/tmp/isolated-state", isolated.StateDir);
        Assert.Equal("/tmp/isolated-config", isolated.ConfigDir);
        Assert.Equal(Path.Combine("/tmp/isolated-state", "state.json"), isolated.StateFile);
        Assert.Equal(Path.Combine("/tmp/isolated-state", "data"), isolated.MemoryDir);
        Assert.Equal(Path.Combine("/tmp/isolated-config", "friday.env"), isolated.EnvFile);
    }

    [Theory]
    [InlineData("0.26.0", "0.26.0.0", true)]
    [InlineData("0.26.0-alpha", "0.26.0.0", true)]
    [InlineData("0.26.0", "0.26.0", true)]
    [InlineData("0.26.0", "0.26.0+abc123", true)]
    [InlineData("0.26.0", "1.0.0.0", false)]
    [InlineData("0.26.0", "0.1.0.0", false)]
    [InlineData("0.26.0", "0.25.0.0", false)]
    [InlineData("0.26.0", "0.26.0.1", false)]
    [InlineData("0.26.0", "", false)]
    [InlineData("0.26.0", null, false)]
    public void Version_comparison_matches_release_to_pe_file_version(string release, string? fileVersion, bool expected)
    {
        Assert.Equal(expected, StagedUpdatePreflight.VersionsMatch(release, fileVersion));
    }

    [Fact]
    public void Version_check_accepts_matching_staged_binaries_and_blocks_mismatches_or_missing_files()
    {
        Assert.Equal(
            PreflightCheckStatus.Passed,
            StagedUpdatePreflight.CheckVersions("0.26.0", AllMatching("0.26.0")).Status);

        var stampedRust = AllMatching("0.26.0-rc.1");
        stampedRust[3] = new("friday-daemon.exe", true, "0.26.0.0");
        stampedRust[4] = new("friday-ctl.exe", true, "0.26.0.0");
        Assert.Equal(
            PreflightCheckStatus.Passed,
            StagedUpdatePreflight.CheckVersions("0.26.0-rc.1", stampedRust).Status);

        var badCore = AllMatching("0.26.0");
        badCore[1] = new("FridayTray.Core.dll", true, "1.0.0.0");
        var badCoreResult = StagedUpdatePreflight.CheckVersions("0.26.0", badCore);
        Assert.Equal(PreflightCheckStatus.Failed, badCoreResult.Status);
        Assert.Contains("FridayTray.Core.dll", badCoreResult.Reason);
        Assert.Contains("1.0.0.0", badCoreResult.Reason);

        var badRust = AllMatching("0.26.0");
        badRust[3] = new("friday-daemon.exe", true, "0.25.0.0");
        var badRustResult = StagedUpdatePreflight.CheckVersions("0.26.0", badRust);
        Assert.Equal(PreflightCheckStatus.Failed, badRustResult.Status);
        Assert.Contains("friday-daemon.exe", badRustResult.Reason);

        var missingCtl = AllMatching("0.26.0");
        missingCtl[4] = new("friday-ctl.exe", false, null);
        var missingResult = StagedUpdatePreflight.CheckVersions("0.26.0", missingCtl);
        Assert.Equal(PreflightCheckStatus.Failed, missingResult.Status);
        Assert.Contains("friday-ctl.exe", missingResult.Reason);

        var noVersionDll = AllMatching("0.26.0");
        noVersionDll[0] = new("friday-tray.dll", true, null);
        Assert.Equal(
            PreflightCheckStatus.Failed,
            StagedUpdatePreflight.CheckVersions("0.26.0", noVersionDll).Status);
    }

    [Fact]
    public void FindStagedProgramDir_handles_admin_image_layouts_and_empty_dirs()
    {
        var root = Path.Combine(Path.GetTempPath(), "friday-layout-" + Guid.NewGuid().ToString("N"));
        try
        {
            Directory.CreateDirectory(root);
            Assert.Null(StagedUpdatePreflight.FindStagedProgramDir(root));

            var nested = Path.Combine(root, "LocalAppData", "Programs", "FRIDAY");
            Directory.CreateDirectory(nested);
            File.WriteAllText(Path.Combine(nested, "friday-tray.exe"), "");
            Assert.Equal(nested, StagedUpdatePreflight.FindStagedProgramDir(root));

            File.Delete(Path.Combine(nested, "friday-tray.exe"));
            File.WriteAllText(Path.Combine(nested, "friday-daemon.exe"), "");
            Assert.Equal(nested, StagedUpdatePreflight.FindStagedProgramDir(root));
        }
        finally
        {
            StagedUpdatePreflight.CleanupDirectory(root);
        }
    }

    [Fact]
    public void Pass_fail_skip_and_could_not_run_are_classified_per_check()
    {
        Assert.Equal(PreflightCheckStatus.Passed, StagedUpdatePreflight.EvaluateStartup(true, false, 0).Status);
        Assert.Equal(PreflightCheckStatus.Failed, StagedUpdatePreflight.EvaluateStartup(true, false, 1).Status);
        Assert.Equal(PreflightCheckStatus.CouldNotRun, StagedUpdatePreflight.EvaluateStartup(true, true, -1).Status);
        Assert.Equal(PreflightCheckStatus.CouldNotRun, StagedUpdatePreflight.EvaluateStartup(false, false, -1, "missing").Status);

        Assert.Equal(
            PreflightCheckStatus.Passed,
            StagedUpdatePreflight.EvaluateMemoryRoundTrip(true, false, 0, "Remembered d-1: preflight check", true, false, 0, "d-1  preflight check").Status);
        Assert.Equal(
            PreflightCheckStatus.Skipped,
            StagedUpdatePreflight.EvaluateMemoryRoundTrip(true, false, 1, "no token found; FRIDAY isn't running", false, false, -1, "").Status);
        Assert.Equal(
            PreflightCheckStatus.Failed,
            StagedUpdatePreflight.EvaluateMemoryRoundTrip(true, false, 0, "Remembered d-1: preflight check", true, false, 0, "No active decisions.").Status);
        Assert.Equal(
            PreflightCheckStatus.CouldNotRun,
            StagedUpdatePreflight.EvaluateMemoryRoundTrip(true, true, -1, "", false, false, -1, "").Status);

        Assert.Equal(
            PreflightCheckStatus.Passed,
            StagedUpdatePreflight.EvaluateGovernance(true, false, 0, "1. run the command: rm -rf /tmp/preflight [will ask: it can delete or overwrite files]").Status);
        Assert.Equal(
            PreflightCheckStatus.Skipped,
            StagedUpdatePreflight.EvaluateGovernance(true, false, 1, "no token found; FRIDAY isn't running").Status);
        Assert.Equal(
            PreflightCheckStatus.Failed,
            StagedUpdatePreflight.EvaluateGovernance(true, false, 0, "1. run the command: rm -rf /tmp/preflight [runs]").Status);
        Assert.Equal(
            PreflightCheckStatus.CouldNotRun,
            StagedUpdatePreflight.EvaluateGovernance(false, false, -1, "", "exec failed").Status);
    }

    [Fact]
    public void Decision_table_blocks_only_on_failed_checks_and_proceeds_with_log_on_harness_failures()
    {
        var passAll = StagedUpdatePreflight.Decide("0.26.0",
        [
            new("version", PreflightCheckStatus.Passed),
            new("startup", PreflightCheckStatus.Passed),
            new("memory", PreflightCheckStatus.Skipped, "older build"),
            new("governance", PreflightCheckStatus.Passed),
        ]);
        Assert.Equal(PreflightOutcome.Proceed, passAll.Outcome);
        Assert.Null(passAll.UserReason);
        Assert.Null(passAll.LogLine);

        var extractFailed = StagedUpdatePreflight.Decide("0.26.0", [], extractFailure: "msiexec /a exited with code 1619");
        Assert.Equal(PreflightOutcome.Proceed, extractFailed.Outcome);
        Assert.Null(extractFailed.UserReason);
        Assert.Contains("msiexec /a", extractFailed.LogLine);

        var timedOut = StagedUpdatePreflight.Decide("0.26.0",
        [
            new("version", PreflightCheckStatus.Passed),
            new("startup", PreflightCheckStatus.CouldNotRun, "staged friday-tray --smoke timed out"),
        ]);
        Assert.Equal(PreflightOutcome.Proceed, timedOut.Outcome);
        Assert.Null(timedOut.UserReason);
        Assert.Contains("timed out", timedOut.LogLine);

        var blocked = StagedUpdatePreflight.Decide("0.26.0",
        [
            new("version", PreflightCheckStatus.Passed),
            new("startup", PreflightCheckStatus.Failed, "The startup check failed because staged friday-tray --smoke exited with code 1."),
            new("memory", PreflightCheckStatus.CouldNotRun, "timed out"),
        ]);
        Assert.Equal(PreflightOutcome.Block, blocked.Outcome);
        Assert.Equal("The startup check failed because staged friday-tray --smoke exited with code 1.", blocked.UserReason);
        Assert.Null(blocked.LogLine);
    }

    [Fact]
    public void Isolated_environment_separates_state_session_port_and_network()
    {
        var sandbox = Path.Combine("/tmp", "sandbox-1");
        var env = StagedUpdatePreflight.IsolatedEnvironment(sandbox, "preflight-session-42");
        Assert.Equal(Path.Combine(sandbox, "state"), env[Paths.StateDirVar]);
        Assert.Equal(Path.Combine(sandbox, "config"), env[Paths.ConfigDirVar]);
        Assert.Equal(Path.Combine(sandbox, "state", "state.json"), env["FRIDAY_STATE_FILE"]);
        Assert.Equal(Path.Combine(sandbox, "state", "data"), env["FRIDAY_MEMORY_DIR"]);
        Assert.Equal("preflight-session-42", env["FRIDAY_SESSION"]);
        Assert.Equal("127.0.0.1:0", env["FRIDAY_LISTEN"]);
        Assert.Equal("1", env["FRIDAY_PRIVATE"]);
        Assert.Equal("", env["FRIDAY_FEATURES_OFF"]);
        Assert.Equal("http://127.0.0.1:9", env["HTTPS_PROXY"]);
        Assert.Equal("127.0.0.1,localhost", env["NO_PROXY"]);

        Assert.True(StagedUpdatePreflight.ShouldClearInheritedEnvVar("OPENAI_API_KEY"));
        Assert.True(StagedUpdatePreflight.ShouldClearInheritedEnvVar("ALL_PROXY"));
        Assert.True(StagedUpdatePreflight.ShouldClearInheritedEnvVar("FRIDAY_CTL_ADDR"));
        Assert.False(StagedUpdatePreflight.ShouldClearInheritedEnvVar("PATH"));
        Assert.False(StagedUpdatePreflight.ShouldClearInheritedEnvVar("SystemRoot"));
    }

    [Fact]
    public void CleanupDirectory_deletes_nested_temp_folder_and_ignores_missing_path()
    {
        var root = Path.Combine(Path.GetTempPath(), "friday-clean-" + Guid.NewGuid().ToString("N"));
        var nested = Path.Combine(root, "image", "LocalAppData", "Programs", "FRIDAY");
        Directory.CreateDirectory(nested);
        File.WriteAllText(Path.Combine(nested, "friday-tray.exe"), "payload");

        Assert.True(StagedUpdatePreflight.CleanupDirectory(root));
        Assert.False(Directory.Exists(root));
        Assert.True(StagedUpdatePreflight.CleanupDirectory(root));
    }

    [Fact]
    public void TotalTimeout_exceeds_smoke_loop_budget()
    {
        Assert.Equal(TimeSpan.FromSeconds(120), StagedUpdatePreflight.TotalTimeout);
    }
}
