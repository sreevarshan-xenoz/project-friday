using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class UpdateInstallTests
{
    [Fact]
    public void The_installer_runs_after_a_pause_with_a_progress_bar_and_no_questions()
    {
        var lines = UpdateInstall.Script(@"C:\Temp\friday-update-1\FRIDAY-0.25.0-x64.msi", "start \"\" \"C:\\x\\friday-tray.exe\"")
            .Split("\r\n", StringSplitOptions.RemoveEmptyEntries);
        Assert.Equal("@echo off", lines[0]);
        Assert.StartsWith("ping -n", lines[1]);
        Assert.Equal("start \"\" /wait msiexec /i \"C:\\Temp\\friday-update-1\\FRIDAY-0.25.0-x64.msi\" /passive /norestart", lines[2]);
    }

    [Fact]
    public void FRIDAY_starts_again_after_the_installer_whether_or_not_it_worked()
    {
        var lines = UpdateInstall.Script("a.msi", "schtasks /Run /TN FRIDAY-elevated")
            .Split("\r\n", StringSplitOptions.RemoveEmptyEntries);
        Assert.Equal("schtasks /Run /TN FRIDAY-elevated", lines[^2]);
        // A tray that died on a file still in use is started again; one that runs is left alone.
        Assert.Equal("for /l %%i in (1,1,3) do @(ping -n 6 127.0.0.1 >nul & %SystemRoot%\\System32\\tasklist.exe | %SystemRoot%\\System32\\find.exe \"friday-tray\" >nul && exit || schtasks /Run /TN FRIDAY-elevated)", lines[^1]);
        // No branch on the installer's exit code: a failed install still brings the old FRIDAY back.
        Assert.DoesNotContain(lines, l => l.StartsWith("if "));
    }

    [Fact]
    public void CleanupIfIncomplete_deletes_dir_only_when_install_did_not_start()
    {
        var dir = Path.Combine(Path.GetTempPath(), "friday-update-test-" + Guid.NewGuid().ToString("N"));
        try
        {
            Directory.CreateDirectory(dir);
            File.WriteAllText(Path.Combine(dir, "SHA256SUMS"), "abc");

            Assert.True(UpdateInstall.CleanupIfIncomplete(dir, installStarted: true));
            Assert.True(Directory.Exists(dir));

            Assert.True(UpdateInstall.CleanupIfIncomplete(dir, installStarted: false));
            Assert.False(Directory.Exists(dir));
        }
        finally
        {
            StagedUpdatePreflight.CleanupDirectory(dir);
        }
    }
}
