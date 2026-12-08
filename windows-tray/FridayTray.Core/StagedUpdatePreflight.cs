namespace FridayTray.Core;

public enum PreflightCheckStatus
{
    Passed,
    Failed,
    Skipped,
    CouldNotRun,
}

public sealed record PreflightCheckResult(string Name, PreflightCheckStatus Status, string Reason = "");

public enum PreflightOutcome
{
    Proceed,
    Block,
}

/// <summary>
/// Final preflight decision: <see cref="PreflightOutcome.Block"/> surfaces a
/// plain one-sentence <see cref="UserReason"/> and leaves the installed FRIDAY
/// untouched; <see cref="PreflightOutcome.Proceed"/> continues the update, with
/// <see cref="LogLine"/> set when preflight could not run cleanly.
/// </summary>
public sealed record PreflightDecision(PreflightOutcome Outcome, string? UserReason, string? LogLine);

/// <summary>Observed presence and PE file version for one staged binary.</summary>
public sealed record StagedFileVersion(string FileName, bool Exists, string? FileVersion);

/// <summary>
/// Pure decision logic for the staged MSI preflight (<c>staged-update-check</c>):
/// locating the unpacked program directory, checking file versions against the
/// release, classifying startup/memory/governance probe results, distinguishing
/// a real check failure from a harness failure, and building the isolated sandbox
/// environment.
/// </summary>
public static class StagedUpdatePreflight
{
    public const string SwitchName = "staged-update-check";
    public const string MemoryProbeText = "preflight check";
    public const string GovernanceGoal = "run rm -rf /tmp/preflight";

    public static readonly TimeSpan TotalTimeout = TimeSpan.FromSeconds(120);

    /// <summary>.NET binaries built with <c>-p:Version</c> that must carry a matching FileVersion.</summary>
    public static readonly string[] RequiredVersionedFiles =
    [
        "friday-tray.dll",
        "FridayTray.Core.dll",
        "friday-windows-host.exe",
    ];

    /// <summary>Rust binaries that must exist in the image and match if stamped with a FileVersion.</summary>
    public static readonly string[] OptionalVersionedFiles =
    [
        "friday-daemon.exe",
        "friday-ctl.exe",
    ];

    public static readonly string[] AllCheckedFiles =
    [
        .. RequiredVersionedFiles,
        .. OptionalVersionedFiles,
    ];

    /// <summary>
    /// Whether <c>staged-update-check</c> is enabled (default ON unless listed
    /// in <c>FRIDAY_FEATURES_OFF</c> in <paramref name="envFile"/> or the process environment).
    /// </summary>
    public static bool IsEnabled(IReadOnlyDictionary<string, string> envFile, string? processFeaturesOff = null)
    {
        if (!AppSettings.FeatureOn(envFile, SwitchName))
            return false;
        if (string.IsNullOrWhiteSpace(processFeaturesOff))
            return true;
        return AppSettings.FeatureOn(
            new Dictionary<string, string>(StringComparer.Ordinal) { [AppSettings.FeaturesOff] = processFeaturesOff },
            SwitchName);
    }

    public static bool IsEnabled(Paths paths, Func<string, string?>? getEnv = null)
    {
        getEnv ??= Environment.GetEnvironmentVariable;
        return IsEnabled(EnvFile.Load(paths.EnvFile), getEnv(AppSettings.FeaturesOff));
    }

    /// <summary>
    /// Finds where <c>msiexec /a</c> unpacked FRIDAY's program files inside
    /// <paramref name="extractRoot"/> (for example <c>LocalAppData\Programs\FRIDAY</c>
    /// or <c>AppData\Local\Programs\FRIDAY</c>), or null if no staged FRIDAY
    /// binaries exist there.
    /// </summary>
    public static string? FindStagedProgramDir(string extractRoot)
    {
        if (string.IsNullOrWhiteSpace(extractRoot) || !Directory.Exists(extractRoot))
            return null;

        string[] markers = ["friday-tray.exe", "friday-tray.dll", "friday-daemon.exe", "friday-ctl.exe"];
        foreach (var marker in markers)
        {
            var direct = Path.Combine(extractRoot, marker);
            if (File.Exists(direct))
                return extractRoot;

            var match = Directory.EnumerateFiles(extractRoot, marker, SearchOption.AllDirectories)
                .OrderBy(p => p.Length)
                .FirstOrDefault();
            if (match is not null)
                return Path.GetDirectoryName(match);
        }

        return null;
    }

    /// <summary>
    /// Compares a release tag version (e.g. <c>0.26.0</c> or <c>0.26.0-alpha</c>)
    /// against a Windows PE <c>FileVersion</c> string (e.g. <c>0.26.0.0</c>).
    /// </summary>
    public static bool VersionsMatch(string releaseVersion, string? fileVersion)
    {
        if (!TryParsePlainVersion(releaseVersion, out var expected, out var expectedHasRevision))
            return false;
        if (!TryParsePlainVersion(fileVersion, out var actual, out _))
            return false;

        if (expected.Major != actual.Major || expected.Minor != actual.Minor || expected.Build != actual.Build)
            return false;

        return expectedHasRevision
            ? expected.Revision == actual.Revision
            : actual.Revision <= 0;
    }

    /// <summary>
    /// Verifies that all five expected binaries exist in the staged image and
    /// carry the release version (or, for native Rust exes without a PE version
    /// resource, do not carry a conflicting version).
    /// </summary>
    public static PreflightCheckResult CheckVersions(string releaseVersion, IReadOnlyList<StagedFileVersion> files)
    {
        if (!TryParsePlainVersion(releaseVersion, out _, out _))
            return new("version", PreflightCheckStatus.CouldNotRun, $"release version '{releaseVersion}' is not a valid version");

        var byName = new Dictionary<string, StagedFileVersion>(StringComparer.OrdinalIgnoreCase);
        foreach (var f in files)
            byName[f.FileName] = f;

        var missing = AllCheckedFiles
            .Where(name => !byName.TryGetValue(name, out var entry) || !entry.Exists)
            .ToList();
        if (missing.Count > 0)
            return new("version", PreflightCheckStatus.Failed,
                $"The version check failed because the staged package is missing {string.Join(", ", missing)}.");

        var expectedPlain = Rollback.Plain(releaseVersion);
        foreach (var name in RequiredVersionedFiles)
        {
            var actual = byName[name].FileVersion;
            if (string.IsNullOrWhiteSpace(actual))
                return new("version", PreflightCheckStatus.Failed,
                    $"The version check failed because {name} has no file version.");
            if (!VersionsMatch(releaseVersion, actual))
                return new("version", PreflightCheckStatus.Failed,
                    $"The version check failed because {name} has file version {actual.Trim()} instead of {expectedPlain}.");
        }

        foreach (var name in OptionalVersionedFiles)
        {
            var actual = byName[name].FileVersion;
            if (!string.IsNullOrWhiteSpace(actual) && !VersionsMatch(releaseVersion, actual))
                return new("version", PreflightCheckStatus.Failed,
                    $"The version check failed because {name} has file version {actual.Trim()} instead of {expectedPlain}.");
        }

        return new("version", PreflightCheckStatus.Passed);
    }

    /// <summary>Classifies the staged <c>friday-tray.exe --smoke</c> run.</summary>
    public static PreflightCheckResult EvaluateStartup(bool started, bool timedOut, int exitCode, string? detail = null)
    {
        if (!started)
            return new("startup", PreflightCheckStatus.CouldNotRun, string.IsNullOrWhiteSpace(detail) ? "could not start staged friday-tray --smoke" : detail);
        if (timedOut)
            return new("startup", PreflightCheckStatus.CouldNotRun, "staged friday-tray --smoke timed out");
        if (exitCode != 0)
            return new("startup", PreflightCheckStatus.Failed, $"The startup check failed because staged friday-tray --smoke exited with code {exitCode}.");
        return new("startup", PreflightCheckStatus.Passed);
    }

    /// <summary>
    /// Detects an older <c>friday-ctl</c> that does not recognize a local subcommand
    /// and therefore fell through to daemon lookup or printed top-level usage.
    /// </summary>
    public static bool IsMissingSubcommand(int exitCode, string? output)
    {
        if (exitCode == 0 || string.IsNullOrWhiteSpace(output))
            return false;

        return output.Contains("no token found", StringComparison.OrdinalIgnoreCase)
            || output.Contains("FRIDAY isn't running", StringComparison.OrdinalIgnoreCase)
            || output.Contains("cannot reach daemon", StringComparison.OrdinalIgnoreCase)
            || output.Contains("unknown command", StringComparison.OrdinalIgnoreCase)
            || output.Contains("unknown subcommand", StringComparison.OrdinalIgnoreCase)
            || output.Contains("usage: friday-ctl <goal", StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>Classifies the staged <c>decisions remember</c> + <c>decisions list</c> round trip.</summary>
    public static PreflightCheckResult EvaluateMemoryRoundTrip(
        bool rememberStarted,
        bool rememberTimedOut,
        int rememberExitCode,
        string? rememberOutput,
        bool listStarted,
        bool listTimedOut,
        int listExitCode,
        string? listOutput,
        string? startError = null)
    {
        if (!rememberStarted)
            return new("memory", PreflightCheckStatus.CouldNotRun, string.IsNullOrWhiteSpace(startError) ? "could not start staged friday-ctl" : startError);
        if (rememberTimedOut)
            return new("memory", PreflightCheckStatus.CouldNotRun, "staged friday-ctl decisions remember timed out");
        if (IsMissingSubcommand(rememberExitCode, rememberOutput)
            || (!string.IsNullOrWhiteSpace(rememberOutput) && rememberOutput.Contains("decisions journal is turned off", StringComparison.OrdinalIgnoreCase)))
            return new("memory", PreflightCheckStatus.Skipped, "decisions subcommand is unavailable in this build");
        if (rememberExitCode != 0)
            return new("memory", PreflightCheckStatus.Failed, $"The memory check failed because staged friday-ctl decisions remember exited with code {rememberExitCode}.");

        if (!listStarted)
            return new("memory", PreflightCheckStatus.CouldNotRun, string.IsNullOrWhiteSpace(startError) ? "could not start staged friday-ctl decisions list" : startError);
        if (listTimedOut)
            return new("memory", PreflightCheckStatus.CouldNotRun, "staged friday-ctl decisions list timed out");
        if (IsMissingSubcommand(listExitCode, listOutput))
            return new("memory", PreflightCheckStatus.Skipped, "decisions list subcommand is unavailable in this build");
        if (listExitCode != 0)
            return new("memory", PreflightCheckStatus.Failed, $"The memory check failed because staged friday-ctl decisions list exited with code {listExitCode}.");
        if (string.IsNullOrEmpty(listOutput) || !listOutput.Contains(MemoryProbeText, StringComparison.Ordinal))
            return new("memory", PreflightCheckStatus.Failed, "The memory check failed because staged friday-ctl decisions list did not return the remembered preflight decision.");

        return new("memory", PreflightCheckStatus.Passed);
    }

    /// <summary>
    /// Classifies the offline, model-free governance check (<c>friday-ctl rehearse</c>
    /// on a destructive command, verifying it marks the hard stop as asking).
    /// </summary>
    public static PreflightCheckResult EvaluateGovernance(
        bool started,
        bool timedOut,
        int exitCode,
        string? output,
        string? startError = null)
    {
        if (!started)
            return new("governance", PreflightCheckStatus.CouldNotRun, string.IsNullOrWhiteSpace(startError) ? "could not start staged friday-ctl rehearse" : startError);
        if (timedOut)
            return new("governance", PreflightCheckStatus.CouldNotRun, "staged friday-ctl rehearse timed out");
        if (IsMissingSubcommand(exitCode, output)
            || (!string.IsNullOrWhiteSpace(output) && output.Contains("Rehearsal is turned off", StringComparison.OrdinalIgnoreCase)))
            return new("governance", PreflightCheckStatus.Skipped, "rehearse subcommand is unavailable in this build");
        if (exitCode != 0)
            return new("governance", PreflightCheckStatus.Failed, $"The governance check failed because staged friday-ctl rehearse exited with code {exitCode}.");
        if (string.IsNullOrEmpty(output) || !output.Contains("will ask", StringComparison.OrdinalIgnoreCase))
            return new("governance", PreflightCheckStatus.Failed, "The governance check failed because staged friday-ctl rehearse did not mark a destructive command as asking first.");

        return new("governance", PreflightCheckStatus.Passed);
    }

    /// <summary>
    /// Combines extraction outcome and check results into the final update decision:
    /// any <see cref="PreflightCheckStatus.Failed"/> check blocks the update with a
    /// plain one-sentence reason; harness failures (<paramref name="extractFailure"/>
    /// or <see cref="PreflightCheckStatus.CouldNotRun"/>) allow the update to
    /// proceed and emit a single log line.
    /// </summary>
    public static PreflightDecision Decide(
        string version,
        IReadOnlyList<PreflightCheckResult> checks,
        string? extractFailure = null)
    {
        var failed = checks.FirstOrDefault(c => c.Status == PreflightCheckStatus.Failed);
        if (failed is not null)
            return new(PreflightOutcome.Block, EnsureOneSentence(failed.Reason, failed.Name), null);

        if (!string.IsNullOrWhiteSpace(extractFailure))
            return new(PreflightOutcome.Proceed, null, $"staged-update-check: could not run preflight for {version} ({SingleLine(extractFailure)}); proceeding with install");

        var couldNotRun = checks.Where(c => c.Status == PreflightCheckStatus.CouldNotRun).ToList();
        if (couldNotRun.Count > 0)
        {
            var why = string.Join("; ", couldNotRun.Select(c => string.IsNullOrWhiteSpace(c.Reason) ? c.Name : SingleLine(c.Reason)));
            return new(PreflightOutcome.Proceed, null, $"staged-update-check: could not run preflight for {version} ({why}); proceeding with install");
        }

        return new(PreflightOutcome.Proceed, null, null);
    }

    /// <summary>
    /// Environment overrides that keep every staged process inside
    /// <paramref name="sandboxRoot"/> with a unique <paramref name="sessionId"/>,
    /// an ephemeral loopback port, and no outbound network access.
    /// </summary>
    public static IReadOnlyDictionary<string, string> IsolatedEnvironment(string sandboxRoot, string sessionId)
    {
        var stateDir = Path.Combine(sandboxRoot, "state");
        var configDir = Path.Combine(sandboxRoot, "config");
        return new Dictionary<string, string>(StringComparer.Ordinal)
        {
            [Paths.StateDirVar] = stateDir,
            [Paths.ConfigDirVar] = configDir,
            ["FRIDAY_STATE_FILE"] = Path.Combine(stateDir, "state.json"),
            ["FRIDAY_MEMORY_DIR"] = Path.Combine(stateDir, "data"),
            ["FRIDAY_SESSION"] = sessionId,
            ["FRIDAY_LISTEN"] = "127.0.0.1:0",
            ["FRIDAY_PRIVATE"] = "1",
            ["FRIDAY_FEATURES_OFF"] = "",
            ["LOCALAPPDATA"] = Path.Combine(sandboxRoot, "localappdata"),
            ["APPDATA"] = Path.Combine(sandboxRoot, "appdata"),
            ["HTTP_PROXY"] = "http://127.0.0.1:9",
            ["HTTPS_PROXY"] = "http://127.0.0.1:9",
            ["NO_PROXY"] = "127.0.0.1,localhost",
            ["http_proxy"] = "http://127.0.0.1:9",
            ["https_proxy"] = "http://127.0.0.1:9",
            ["no_proxy"] = "127.0.0.1,localhost",
        };
    }

    /// <summary>
    /// Inherited environment variables stripped before running staged binaries so
    /// user keys, daemon address overrides, or proxy settings cannot leak in.
    /// </summary>
    public static bool ShouldClearInheritedEnvVar(string name) =>
        name is "ALL_PROXY" or "all_proxy"
            or "FRIDAY_CTL_ADDR" or "FRIDAY_CTL_TOKEN"
            or "FRIDAY_AUTONOMY" or "FRIDAY_LOCAL_FIRST"
            or "FRIDAY_CONTEXT_PROVIDER" or "FRIDAY_AGENT_CLIS"
            or "LLAMACPP_ENABLED" or "LLAMACPP_BASE_URL" or "OLLAMA_HOST"
        || name.EndsWith("_API_KEY", StringComparison.OrdinalIgnoreCase);

    /// <summary>Best-effort recursive cleanup of a temporary preflight directory.</summary>
    public static bool CleanupDirectory(string? path)
    {
        if (string.IsNullOrWhiteSpace(path) || !Directory.Exists(path))
            return true;
        try
        {
            Directory.Delete(path, recursive: true);
            return true;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return false;
        }
    }

    private static bool TryParsePlainVersion(string? raw, out Version parsed, out bool hasRevision)
    {
        parsed = new Version(0, 0, 0, 0);
        hasRevision = false;
        if (string.IsNullOrWhiteSpace(raw))
            return false;

        var token = raw.Trim().Split([' ', '\t', '-', '+'], 2, StringSplitOptions.RemoveEmptyEntries)[0];
        if (!Version.TryParse(token, out var v) || v.Minor < 0)
            return false;

        hasRevision = v.Revision >= 0;
        parsed = new Version(v.Major, v.Minor, v.Build < 0 ? 0 : v.Build, v.Revision < 0 ? 0 : v.Revision);
        return true;
    }

    private static string EnsureOneSentence(string? reason, string checkName)
    {
        var text = SingleLine(string.IsNullOrWhiteSpace(reason) ? $"The {checkName} check failed" : reason);
        return text.EndsWith('.') ? text : text + ".";
    }

    private static string SingleLine(string text) =>
        string.Join(' ', text.Split(['\r', '\n'], StringSplitOptions.RemoveEmptyEntries)).Trim();
}
