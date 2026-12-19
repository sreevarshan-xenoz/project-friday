using System.Diagnostics;
using System.Net.Http;
using FridayTray.Core;

namespace FridayTray;

/// <summary>The network half of <see cref="Updates"/>: asks GitHub, downloads, checks, runs the MSI.</summary>
internal static class Updater
{
    public static string Current
    {
        get
        {
            var v = typeof(Updater).Assembly.GetName().Version;
            return $"{v?.Major}.{v?.Minor}.{v?.Build}";
        }
    }

    private static HttpClient Http(TimeSpan timeout)
    {
        var handler = new HttpClientHandler();
        try
        {
            var proxy = ProxySetting.Current(EnvFile.Load(Paths.ForCurrentUser().EnvFile));
            if (proxy is not null)
                handler.Proxy = new System.Net.WebProxy(proxy);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or UriFormatException) { }
        var http = new HttpClient(handler) { Timeout = timeout };
        http.DefaultRequestHeaders.UserAgent.ParseAdd("FRIDAY-tray/" + Current);
        return http;
    }

    /// <summary>The newest release when it is newer than this one; null when it isn't or GitHub can't be reached.</summary>
    public static async Task<Release?> NewerAsync() => (await CheckAsync()).Newer;

    /// <summary>The newer release, if any, and whether GitHub's answer was read at all (so "up to date" and "couldn't check" differ).</summary>
    public static async Task<(Release? Newer, bool Reached)> CheckAsync()
    {
        try
        {
            using var http = Http(TimeSpan.FromSeconds(15));
            var r = Updates.Parse(await http.GetStringAsync(Updates.LatestUrl));
            return (r is not null && Updates.Newer(r.Version, Current) ? r : null, r is not null);
        }
        catch (Exception e) when (e is HttpRequestException or TaskCanceledException)
        {
            return (null, false);
        }
    }

    /// <summary>Downloads the MSI, checks it against SHA256SUMS, runs the staged
    /// preflight when <c>staged-update-check</c> is on, and opens the installer.
    /// With <paramref name="keepIn"/>, the MSI of the version installed now is kept
    /// first, so a bad update can revert itself (<see cref="Rollback"/>). Returns
    /// what went wrong, or null.</summary>
    public static async Task<string?> InstallAsync(Release r, Paths? keepIn = null, Action<string>? progress = null, string? startCommand = null, Paths? settingsPaths = null)
    {
        // A folder of its own each time: nothing else can have put a file there.
        var dir = Path.Combine(Path.GetTempPath(), "friday-update-" + Guid.NewGuid().ToString("N"));
        var keepDir = false;
        try
        {
            using var http = Http(TimeSpan.FromMinutes(10));
            var (path, problem) = await FetchAsync(http, r, dir);
            if (path is null)
                return problem;
            var activePaths = settingsPaths ?? keepIn ?? Paths.ForCurrentUser();
            if (StagedUpdatePreflight.IsEnabled(activePaths))
            {
                progress?.Invoke("Checking the new version before installing…");
                var decision = await RunPreflightAsync(r.Version, path);
                if (decision.LogLine is not null)
                    LogPreflight(activePaths, decision.LogLine);
                if (decision.Outcome == PreflightOutcome.Block)
                    return decision.UserReason ?? $"FRIDAY {r.Version} failed the pre-install check.";
            }
            if (keepIn is not null)
                await KeepForRollbackAsync(http, keepIn, r, path);
            // The installer runs from a script of its own, started now and waiting a
            // moment: the caller quits the tray right after this returns (its daemon and
            // host go with it), so no FRIDAY process holds a file the installer replaces.
            progress?.Invoke("Downloaded and checked. FRIDAY closes now; the installer shows its progress and FRIDAY starts again when it finishes.");
            var script = Path.Combine(dir, "install.cmd");
            await File.WriteAllTextAsync(script, UpdateInstall.Script(path, startCommand ?? $"start \"\" \"{Environment.ProcessPath}\""));
            Process.Start(new ProcessStartInfo("cmd.exe") { ArgumentList = { "/c", script }, UseShellExecute = false, CreateNoWindow = true });
            keepDir = true;
            return null;
        }
        catch (Exception e) when (e is HttpRequestException or TaskCanceledException or IOException or UnauthorizedAccessException or System.ComponentModel.Win32Exception)
        {
            return e.Message;
        }
        finally
        {
            UpdateInstall.CleanupIfIncomplete(dir, keepDir);
        }
    }

    private sealed record ProcessRunResult(bool Started, bool TimedOut, int ExitCode, string Output, string? StartError = null);

    private static async Task<PreflightDecision> RunPreflightAsync(string version, string msiPath)
    {
        var stageRoot = Path.Combine(Path.GetTempPath(), "friday-preflight-" + Guid.NewGuid().ToString("N"));
        try
        {
            var imageDir = Path.GetFullPath(Path.Combine(stageRoot, "image")).TrimEnd(Path.DirectorySeparatorChar);
            var sandboxRoot = Path.Combine(stageRoot, "sandbox");
            var projectDir = Path.Combine(sandboxRoot, "project");
            Directory.CreateDirectory(imageDir);
            Directory.CreateDirectory(projectDir);

            using var budget = new CancellationTokenSource(StagedUpdatePreflight.TotalTimeout);

            var extract = await RunProcessAsync(
                "msiexec.exe",
                ["/a", msiPath, "/qn", $"TARGETDIR={imageDir}"],
                stageRoot,
                envOverrides: null,
                clearInheritedEnv: false,
                budget.Token);
            if (!extract.Started)
                return StagedUpdatePreflight.Decide(version, [], extractFailure: extract.StartError ?? "msiexec /a could not start");
            if (extract.TimedOut)
                return StagedUpdatePreflight.Decide(version, [], extractFailure: "msiexec /a timed out");
            if (extract.ExitCode != 0)
                return StagedUpdatePreflight.Decide(version, [], extractFailure: $"msiexec /a exited with code {extract.ExitCode}");

            var stagedDir = StagedUpdatePreflight.FindStagedProgramDir(imageDir);
            if (stagedDir is null)
                return StagedUpdatePreflight.Decide(version, [], extractFailure: "msiexec /a produced no staged FRIDAY files");

            var results = new List<PreflightCheckResult>();

            var fileVersions = StagedUpdatePreflight.AllCheckedFiles
                .Select(name =>
                {
                    var full = Path.Combine(stagedDir, name);
                    if (!File.Exists(full))
                        return new StagedFileVersion(name, false, null);
                    var fv = FileVersionInfo.GetVersionInfo(full).FileVersion;
                    return new StagedFileVersion(name, true, fv);
                })
                .ToList();
            var versionCheck = StagedUpdatePreflight.CheckVersions(version, fileVersions);
            results.Add(versionCheck);
            if (versionCheck.Status == PreflightCheckStatus.Failed)
                return StagedUpdatePreflight.Decide(version, results);

            var sessionId = "preflight-" + Guid.NewGuid().ToString("N");
            var isolatedEnv = StagedUpdatePreflight.IsolatedEnvironment(sandboxRoot, sessionId);
            foreach (var dirKey in new[] { Paths.StateDirVar, Paths.ConfigDirVar, "LOCALAPPDATA", "APPDATA" })
                Directory.CreateDirectory(isolatedEnv[dirKey]);

            var smokeExe = Path.Combine(stagedDir, "friday-tray.exe");
            var smokeRun = File.Exists(smokeExe)
                ? await RunProcessAsync(smokeExe, ["--smoke"], stagedDir, isolatedEnv, clearInheritedEnv: true, budget.Token)
                : new ProcessRunResult(false, false, -1, "", "staged friday-tray.exe is missing");
            var startupCheck = StagedUpdatePreflight.EvaluateStartup(smokeRun.Started, smokeRun.TimedOut, smokeRun.ExitCode, smokeRun.StartError);
            results.Add(startupCheck);
            if (startupCheck.Status == PreflightCheckStatus.Failed)
                return StagedUpdatePreflight.Decide(version, results);

            var ctlExe = Path.Combine(stagedDir, "friday-ctl.exe");
            var rememberRun = await RunProcessAsync(
                ctlExe,
                ["decisions", "remember", StagedUpdatePreflight.MemoryProbeText, "--project", projectDir],
                stagedDir,
                isolatedEnv,
                clearInheritedEnv: true,
                budget.Token);
            ProcessRunResult listRun = rememberRun.Started && !rememberRun.TimedOut && rememberRun.ExitCode == 0
                ? await RunProcessAsync(
                    ctlExe,
                    ["decisions", "list", "--project", projectDir],
                    stagedDir,
                    isolatedEnv,
                    clearInheritedEnv: true,
                    budget.Token)
                : new ProcessRunResult(false, false, -1, "");
            var memoryCheck = StagedUpdatePreflight.EvaluateMemoryRoundTrip(
                rememberRun.Started,
                rememberRun.TimedOut,
                rememberRun.ExitCode,
                rememberRun.Output,
                listRun.Started,
                listRun.TimedOut,
                listRun.ExitCode,
                listRun.Output,
                rememberRun.StartError ?? listRun.StartError);
            results.Add(memoryCheck);
            if (memoryCheck.Status == PreflightCheckStatus.Failed)
                return StagedUpdatePreflight.Decide(version, results);

            var rehearseRun = await RunProcessAsync(
                ctlExe,
                ["rehearse", StagedUpdatePreflight.GovernanceGoal],
                stagedDir,
                isolatedEnv,
                clearInheritedEnv: true,
                budget.Token);
            var governanceCheck = StagedUpdatePreflight.EvaluateGovernance(
                rehearseRun.Started,
                rehearseRun.TimedOut,
                rehearseRun.ExitCode,
                rehearseRun.Output,
                rehearseRun.StartError);
            results.Add(governanceCheck);

            return StagedUpdatePreflight.Decide(version, results);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.ComponentModel.Win32Exception or OperationCanceledException)
        {
            return StagedUpdatePreflight.Decide(version, [], extractFailure: e.Message);
        }
        finally
        {
            StagedUpdatePreflight.CleanupDirectory(stageRoot);
        }
    }

    private static async Task<ProcessRunResult> RunProcessAsync(
        string exe,
        IEnumerable<string> args,
        string workingDirectory,
        IReadOnlyDictionary<string, string>? envOverrides,
        bool clearInheritedEnv,
        CancellationToken cancel)
    {
        if (cancel.IsCancellationRequested)
            return new ProcessRunResult(true, true, -1, "");

        var psi = new ProcessStartInfo(exe)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            StandardOutputEncoding = System.Text.Encoding.UTF8,
            StandardErrorEncoding = System.Text.Encoding.UTF8,
            WorkingDirectory = workingDirectory,
        };
        foreach (var a in args)
            psi.ArgumentList.Add(a);

        if (clearInheritedEnv)
        {
            foreach (var key in psi.Environment.Keys.Where(StagedUpdatePreflight.ShouldClearInheritedEnvVar).ToList())
                psi.Environment.Remove(key);
        }
        if (envOverrides is not null)
        {
            foreach (var (k, v) in envOverrides)
                psi.Environment[k] = v;
        }

        using var p = new Process { StartInfo = psi };
        try
        {
            if (!p.Start())
                return new ProcessRunResult(false, false, -1, "", $"could not start {Path.GetFileName(exe)}");
        }
        catch (Exception e) when (e is System.ComponentModel.Win32Exception or IOException or InvalidOperationException)
        {
            return new ProcessRunResult(false, false, -1, "", e.Message);
        }

        var stdoutTask = p.StandardOutput.ReadToEndAsync();
        var stderrTask = p.StandardError.ReadToEndAsync();
        try
        {
            await p.WaitForExitAsync(cancel);
            var combined = (await stdoutTask) + (await stderrTask);
            return new ProcessRunResult(true, false, p.ExitCode, combined);
        }
        catch (OperationCanceledException)
        {
            try
            {
                p.Kill(entireProcessTree: true);
                p.WaitForExit(2000);
            }
            catch (InvalidOperationException) { }
            catch (System.ComponentModel.Win32Exception) { }
            return new ProcessRunResult(true, true, -1, "");
        }
    }

    private static void LogPreflight(Paths paths, string line)
    {
        try
        {
            Directory.CreateDirectory(paths.LogDir);
            File.AppendAllText(Path.Combine(paths.LogDir, "friday-tray.log"), $"[{DateTime.UtcNow:O}] {line}{Environment.NewLine}");
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
        }
    }

    /// <summary>The release's MSI, downloaded into <paramref name="dir"/> and checked
    /// against its signed SHA256SUMS; or null and what went wrong.</summary>
    private static async Task<(string? Path, string? Problem)> FetchAsync(HttpClient http, Release r, string dir)
    {
        var sums = await http.GetByteArrayAsync(r.SumsUrl);
        byte[] sig;
        try { sig = await http.GetByteArrayAsync(r.SigUrl); }
        catch (HttpRequestException) { sig = []; }
        if (!Updates.Signed(sums, sig))
            return (null, "This release isn't signed with FRIDAY's update key, so it wasn't downloaded.");
        var expected = Updates.ExpectedSha(System.Text.Encoding.UTF8.GetString(sums), r.MsiName);
        if (expected is null)
            return (null, $"The release's checksum file doesn't list {r.MsiName}.");
        Directory.CreateDirectory(dir);
        // Kept beside it, so a kept MSI can be checked again later (Rollback.Verified).
        await File.WriteAllBytesAsync(Path.Combine(dir, "SHA256SUMS"), sums);
        await File.WriteAllBytesAsync(Path.Combine(dir, "SHA256SUMS.sig"), sig);
        var path = Path.Combine(dir, r.MsiName);
        await using (var body = await http.GetStreamAsync(r.MsiUrl))
        await using (var file = File.Create(path))
            await body.CopyToAsync(file);
        if (Updates.Sha256(path) != expected)
        {
            File.Delete(path);
            return (null, "The download doesn't match the release's checksum, so it wasn't opened.");
        }
        return (path, null);
    }

    /// <summary>Keeps this version's MSI and the new one, and the plan that says which is
    /// which. Without this version's MSI (a build that was never released, GitHub
    /// unreachable) the update goes ahead with nothing to go back to.</summary>
    private static async Task KeepForRollbackAsync(HttpClient http, Paths paths, Release next, string nextMsi)
    {
        // Gathered beside the folder and swapped in whole: a failed download
        // leaves the plan that was there as it was.
        var dir = paths.RollbackDir + ".next";
        try
        {
            if (Directory.Exists(dir))
                Directory.Delete(dir, recursive: true);
            var now = Updates.Parse(await http.GetStringAsync(Updates.TagUrl(Current)));
            if (now is null || Rollback.Plain(now.Version) != Current)
                return;
            var (oldMsi, _) = await FetchAsync(http, now, Path.Combine(dir, "old"));
            if (oldMsi is null)
                return;
            var newDir = Path.Combine(dir, "new");
            Directory.CreateDirectory(newDir);
            foreach (var f in new[] { nextMsi, Path.Combine(Path.GetDirectoryName(nextMsi)!, "SHA256SUMS"), Path.Combine(Path.GetDirectoryName(nextMsi)!, "SHA256SUMS.sig") })
                File.Copy(f, Path.Combine(newDir, Path.GetFileName(f)), overwrite: true);
            if (Directory.Exists(paths.RollbackDir))
                Directory.Delete(paths.RollbackDir, recursive: true);
            // A virus scanner often still holds a file it just read: try again for a bit.
            for (var i = 0; ; i++)
            {
                try
                {
                    Directory.Move(dir, paths.RollbackDir);
                    break;
                }
                catch (Exception e) when (i < 10 && e is IOException or UnauthorizedAccessException)
                {
                    await Task.Delay(1000);
                }
            }
            Rollback.Write(paths.RollbackFile, new RollbackPlan(Current, Rollback.Plain(next.Version),
                Path.Combine(paths.RollbackDir, "old", now.MsiName), Path.Combine(paths.RollbackDir, "new", next.MsiName), DateTime.UtcNow));
        }
        catch (Exception e) when (e is HttpRequestException or TaskCanceledException or IOException or UnauthorizedAccessException)
        {
            // Nothing to go back to: the update itself still goes ahead.
        }
    }
}
