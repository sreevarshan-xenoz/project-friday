namespace FridayTray.Core;

/// <summary>The script an update runs after the tray has quit, so the installer finds no
/// FRIDAY process holding a file: it waits a moment, installs with a progress bar and no
/// questions, then starts FRIDAY again (the new one, or the old one if the install failed).</summary>
public static class UpdateInstall
{
    /// <param name="startCommand">The command line that starts FRIDAY again (through its task when administrator start-up is on).</param>
    public static string Script(string msi, string startCommand)
    {
        var lines = new[]
        {
            "@echo off",
            // A few seconds for the tray to finish quitting (ping, as timeout needs a console).
            "ping -n 4 127.0.0.1 >nul",
            $"start \"\" /wait msiexec /i \"{msi}\" /passive /norestart",
            startCommand,
            // The new files can still be in use for a moment (a virus scan), and the tray dies on
            // that: look again after 5 s, three times at most, and start one that is not running.
            // Full paths: Git for Windows can put another find first.
            $"for /l %%i in (1,1,3) do @(ping -n 6 127.0.0.1 >nul & %SystemRoot%\\System32\\tasklist.exe | %SystemRoot%\\System32\\find.exe \"friday-tray\" >nul && exit || {startCommand})",
        };
        return string.Join("\r\n", lines) + "\r\n";
    }

    /// <summary>Removes a staged update directory unless the install script was started to use it.</summary>
    public static bool CleanupIfIncomplete(string? dir, bool installStarted) =>
        installStarted || StagedUpdatePreflight.CleanupDirectory(dir);
}
