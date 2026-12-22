namespace WindowsHost.Start;

/// <summary>A Start menu shortcut as it was read: its name (the file's name, which is what the
/// menu shows), the target Windows resolved, its arguments, and whether it asks to run as
/// administrator.</summary>
public sealed record ShortcutFacts(string Name, string Target, string Arguments, bool RunAsAdmin, bool Unreadable = false);

/// <summary>
/// The ONE rule for which Start menu shortcuts the exact open ("open Notepad" with no model) may
/// start, used by both host verbs (<c>startapps</c> lists, <c>openstart</c> starts after reading the
/// shortcut again). No Windows API is used here, so every rule is unit-tested
/// (windows-host.Tests). The order matters: every check on the TEXT of the target comes before the
/// one that touches a file, so a shortcut to a network path or a device never causes a connection.
/// </summary>
public static class StartEligibility
{
    /// <summary>Most shortcuts read from one menu, and the deepest folder.</summary>
    public const int MaxShortcuts = 3000, MaxDepth = 5;
    /// <summary>A shortcut file bigger than this is not read (a real one is a few KB).</summary>
    public const long MaxShortcutBytes = 64 * 1024;

    // Words that make a name no program to open: the Start menu's own uninstallers, installers,
    // help, website, document and manual shortcuts.
    private static readonly string[] NoiseWords =
    [
        "uninstall", "install", "setup", "readme", "help", "documentation", "release notes", "license",
        "website", "web site", "manual", "online", "support", "changelog", "what's new", "whats new",
    ];

    // Names that remove, shut down, restart, log out, lock, suspend or run as another user: a word
    // that STARTS with one of these (the Linux list, find_launch.rs BLOCKED_PREFIXES, as far as it
    // means anything on Windows), and whole words that are one.
    private static readonly string[] BlockedPrefixes =
    [
        "remove", "delete", "erase", "wipe", "shred", "trash", "reset", "kill", "lock", "shutdown",
        "poweroff", "reboot", "restart", "logout", "logoff", "suspend", "hibernate", "runas",
    ];
    private static readonly string[] BlockedWords = ["su", "sudo", "format", "eval"];
    private static readonly string[] BlockedPairs = ["shut down", "power off", "log out", "sign out", "switch user", "run as"];

    // Programs a shortcut may not start, by the target's file name without .exe: command
    // interpreters, script hosts and interpreters, installers and package managers,
    // system-changing tools, and the programs Windows uses to run something else.
    private static readonly HashSet<string> BlockedPrograms = new(StringComparer.OrdinalIgnoreCase)
    {
        "cmd", "powershell", "powershell_ise", "pwsh", "wscript", "cscript", "mshta", "rundll32", "regsvr32",
        "msiexec", "reg", "regedit", "schtasks", "sc", "net", "net1", "netsh", "wmic", "bcdedit", "diskpart",
        "format", "cipher", "takeown", "icacls", "runas", "wsl", "bash", "sh", "certutil", "bitsadmin",
        "taskkill", "explorer", "hh", "control", "mmc", "forfiles", "pcalua", "msdt", "installutil",
        "msbuild", "cmstp", "python", "pythonw", "py", "pyw", "node", "perl", "ruby", "java", "javaw", "dotnet",
        "winget", "choco", "scoop", "npm", "pip", "fodhelper", "sdclt", "conhost", "start", "msix",
        "appinstaller", "setup", "install", "installer", "uninstall", "unins000", "unins001", "uninst",
    };

    /// <summary><c>null</c> when the shortcut may be listed and started; otherwise why not.
    /// <paramref name="isFixedDrive"/> says whether a drive letter is a fixed local disk;
    /// <paramref name="fileExists"/> is called last, and only for a target that passed every text rule.</summary>
    public static string? Reject(ShortcutFacts f, Func<char, bool> isFixedDrive, Func<string, bool> fileExists)
    {
        if (f.Unreadable) return "the shortcut could not be read";
        var name = f.Name;
        if (name.Length == 0 || name.Length > 100 || name != name.Trim()) return "the name is empty, too long or has edge spaces";
        if (name.Any(c => !(c < 128 && (char.IsLetterOrDigit(c) || c is ' ' or '.' or '_' or '-' or '+'))))
            return "the name has characters outside letters, digits, space and . _ - +";
        var lower = name.ToLowerInvariant();
        if (NoiseWords.Any(n => lower.Contains(n, StringComparison.Ordinal))) return "uninstaller, installer, help, website or manual";
        var words = lower.Split([' ', '.', '_', '-', '+'], StringSplitOptions.RemoveEmptyEntries);
        if (words.Any(w => BlockedWords.Contains(w) || BlockedPrefixes.Any(p => w.StartsWith(p, StringComparison.Ordinal))))
            return "a name that removes, shuts down, restarts, locks or runs as another user";
        var spaced = " " + string.Join(' ', words) + " ";
        if (BlockedPairs.Any(p => spaced.Contains(" " + p + " "))) return "a name that shuts down, signs out or switches user";
        if (f.RunAsAdmin) return "runs as administrator";
        if (f.Arguments.Trim().Length > 0) return "has arguments";
        var t = f.Target;
        if (t.Length == 0) return "no target";
        if (t.Contains('%')) return "an environment variable that did not resolve";
        // A full local path: drive letter, colon, backslash. Never a UNC or device path (\\server\share,
        // \\?\, \\.\), a relative path, a path with .. or another colon (a stream), or a slash.
        if (t.Length < 4 || !(t[0] < 128 && char.IsLetter(t[0])) || t[1] != ':' || t[2] != '\\') return "not a full local path";
        if (t.IndexOf(':', 2) >= 0 || t.Contains('/') || t.Contains("\\\\", StringComparison.Ordinal)) return "not a plain local path";
        if (t.Split('\\').Any(s => s == ".." || s == ".")) return "a relative part in the path";
        if (!isFixedDrive(char.ToUpperInvariant(t[0]))) return "not on a fixed drive";
        var file = t[(t.LastIndexOf('\\') + 1)..];
        if (!file.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) || file.Length <= 4) return "not a program (.exe)";
        if (BlockedPrograms.Contains(file[..^4])) return "a shell, script host, installer or system tool";
        // The first access to anything the shortcut names.
        if (!fileExists(t)) return "the program is missing";
        return null;
    }

    /// <summary>The program for a name: every shortcut called that (the same name in the all-users and
    /// the per-user menu, in any folder) must be eligible and name the same program. One that is not,
    /// or one that names another program, makes the name no row at all: the person (or the model) must
    /// say which.</summary>
    public static string? OneTarget(IEnumerable<ShortcutFacts> sameName, Func<char, bool> isFixedDrive, Func<string, bool> fileExists)
    {
        string? target = null;
        var any = false;
        foreach (var f in sameName)
        {
            any = true;
            if (Reject(f, isFixedDrive, fileExists) is not null) return null;
            if (target is not null && !string.Equals(target, f.Target, StringComparison.OrdinalIgnoreCase)) return null;
            target ??= f.Target;
        }
        return any ? target : null;
    }

    /// <summary>The key a row is asked back by: the name and program it was listed for.</summary>
    public static string KeyOf(string name, string target)
    {
        var bytes = System.Security.Cryptography.SHA256.HashData(
            System.Text.Encoding.UTF8.GetBytes(name.ToLowerInvariant() + "|" + target.ToLowerInvariant()));
        return Convert.ToHexString(bytes)[..16].ToLowerInvariant();
    }

    /// <summary>Whether a started row is still what was listed: the name, the program and the key all
    /// equal what was read just now.</summary>
    public static bool Same(string name, string key, string target, string nowName, string nowTarget) =>
        string.Equals(name, nowName, StringComparison.OrdinalIgnoreCase)
        && string.Equals(target, nowTarget, StringComparison.OrdinalIgnoreCase)
        && key == KeyOf(nowName, nowTarget);
}
