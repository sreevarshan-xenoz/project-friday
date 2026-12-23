namespace WindowsHost.Start;

/// <summary>A Start menu shortcut as it was read: its name (the file's name, which is what the
/// menu shows), the target Windows resolved, its arguments, and whether it asks to run as
/// administrator.</summary>
public sealed record ShortcutFacts(string Name, string Target, string Arguments, bool RunAsAdmin, bool Unreadable = false, bool Advertised = false);

/// <summary>What one part of a path is, looked at WITHOUT following it (a link is never entered).</summary>
public enum PathPart { Missing, Plain, Link }

/// <summary>The few things eligibility must ask the machine, so the rules can be tested without one:
/// whether a drive letter is a fixed disk, what a part of a path is (no link followed), whether the
/// file exists (asked last), and WHERE a program may live: under one of <paramref name="Roots"/> (the
/// Program Files folders and the per-user Programs folder, from Windows' known folders) or exactly one
/// of <paramref name="Accessories"/> (full paths of a short list of ordinary Windows programs). <paramref name="LongForm"/>
/// turns a path with short (8.3) names into its long form (null when it cannot).</summary>
public sealed record Probe(
    Func<char, bool> IsFixedDrive,
    Func<string, PathPart> Part,
    Func<string, bool> FileExists,
    IReadOnlyList<string> Roots,
    IReadOnlySet<string> Accessories,
    Func<string, string?> LongForm);

/// <summary>
/// The ONE rule for which Start menu shortcuts the exact open ("open Notepad" with no model) may
/// start, used by both host verbs (<c>startapps</c> lists, <c>openstart</c> starts after reading the
/// shortcut again). No Windows API is used here, so every rule is unit-tested
/// (windows-host.Tests). The order matters: every check on the TEXT of the target comes before the
/// one that touches a file, so a shortcut to a network path or a device never causes a connection.
/// </summary>
public static class StartEligibility
{
    /// <summary>Most shortcuts read from the menu folders together, and the deepest folder (the top folder
    /// is level 0). A menu with more shortcuts than this, or a shortcut deeper than this, gives NO rows at all.</summary>
    public const int MaxShortcuts = 3000, MaxDepth = 10;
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

    /// <summary>The ordinary Windows accessories a shortcut may start from the Windows folder, as paths
    /// under it. Everything else in the Windows folder goes to the model.</summary>
    public static readonly string[] AccessoryFiles =
    [
        @"notepad.exe", @"System32\notepad.exe", @"System32\mspaint.exe", @"System32\calc.exe",
        @"System32\SnippingTool.exe", @"System32\charmap.exe",
    ];

    // A second layer on top of "allowed by place": an interpreter with a version number in its name
    // (python3, python3.12, pythonw3, node18, php8) is never a program to start.
    private static readonly System.Text.RegularExpressions.Regex VersionedInterpreter = new(
        @"(python|pythonw|pyw|perl|ruby|node|php|lua|java|javaw|powershell|pwsh|wsl|bash)[0-9]",
        System.Text.RegularExpressions.RegexOptions.IgnoreCase | System.Text.RegularExpressions.RegexOptions.CultureInvariant);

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
        // Ends or changes the session, the machine or its power, at once and with no arguments.
        "logoff", "shutdown", "powercfg", "vssadmin", "wbadmin", "dism", "pnputil", "wusa", "diskshadow",
        "sdelete", "lockworkstation", "tsdiscon", "tscon", "rstrui", "recoverydrive", "systemreset",
        // More interpreters, compilers, terminals, subsystem launchers and programs that run others.
        "deno", "bun", "lua", "php", "rscript", "autohotkey", "autoit3", "csc", "vbc", "jsc", "wt", "ubuntu", "debian",
        "regasm", "regsvcs", "odbcconf", "mavinject", "infdefaultinstall", "presentationhost", "pcwrun",
        "scriptrunner", "cmdl32", "ieexec", "update", "squirrel", "updater", "wmplayer_setup", "runonce",
    };

    /// <summary><c>null</c> when the shortcut may be listed and started; otherwise why not.
    /// <paramref name="isFixedDrive"/> says whether a drive letter is a fixed local disk;
    /// <paramref name="fileExists"/> is called last, and only for a target that passed every text rule.</summary>
    public static string? Reject(ShortcutFacts f, Probe probe)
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
        if (f.Advertised) return "a Windows Installer (advertised) shortcut";
        if (f.Arguments.Trim().Length > 0) return "has arguments";
        var t = f.Target;
        if (t.Length == 0) return "no target";
        if (t.Contains('%')) return "an environment variable that did not resolve";
        // Pass 1, on the text the shortcut holds: its shape, the drive, the part-by-part look for links.
        var why = TextRules(t, probe) ?? LinkRules(t, probe);
        if (why is not null) return why;
        // A short (8.3) name (an installer wrote one, or a user folder is shortened) hides the real one:
        // the path is turned into its long form, and EVERY rule runs again on that. A path that cannot
        // be turned is refused; a long name that really holds a tilde is judged like any other.
        var longPath = probe.LongForm(t);
        if (longPath is null) return "the long form of the path could not be found";
        if (!string.Equals(longPath, t, StringComparison.OrdinalIgnoreCase))
        {
            why = TextRules(longPath, probe) ?? LinkRules(longPath, probe);
            if (why is not null) return why;
        }
        why = ProgramRules(longPath, probe);
        if (why is not null) return why;
        return probe.FileExists(longPath) ? null : "the program is missing";
    }

    /// <summary>The target as it will be started: its long form (Reject must have passed).</summary>
    private static string Start(string target, Probe probe) => probe.LongForm(target) ?? target;

    // A full local path: drive letter, colon, backslash. Never a UNC or device path (\\server\share,
    // \\?\, \\.\), a relative path, a path with .. or another colon (a stream), or a slash. No access to
    // anything but the drive letter's type.
    private static string? TextRules(string t, Probe probe)
    {
        if (t.Length < 4 || !(t[0] < 128 && char.IsLetter(t[0])) || t[1] != ':' || t[2] != '\\') return "not a full local path";
        if (t.IndexOf(':', 2) >= 0 || t.Contains('/') || t.Contains("\\\\", StringComparison.Ordinal)) return "not a plain local path";
        var parts = t.Split('\\');
        if (parts.Any(s => s == ".." || s == ".")) return "a relative part in the path";
        // A part ending in a dot or space is not what it looks like.
        if (parts.Skip(1).Any(s => s.EndsWith('.') || s.EndsWith(' '))) return "a part of the path ends in a dot or a space";
        if (!probe.IsFixedDrive(char.ToUpperInvariant(t[0]))) return "not on a fixed drive";
        var file = parts[^1];
        if (!file.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) || file.Length <= 4) return "not a program (.exe)";
        var stem = file[..^4];
        if (BlockedPrograms.Contains(stem) || VersionedInterpreter.IsMatch(stem)) return "a shell, script host, installer or system tool";
        return null;
    }

    // The first access to anything the shortcut names: every part of the path from the drive down is
    // looked at WITHOUT following it, so a junction, a symbolic link or an app execution alias is refused
    // before any file is opened (and a link to a network share is never entered).
    private static string? LinkRules(string t, Probe probe)
    {
        var parts = t.Split('\\');
        for (var i = 2; i <= parts.Length; i++)
        {
            var part = probe.Part(string.Join('\\', parts.Take(i)));
            if (part == PathPart.Link) return "a link, junction or app execution alias in the path";
            if (part == PathPart.Missing) return "the program is missing";
        }
        return null;
    }

    // Allowed by PLACE (the first rule; the name lists are a second layer): under Program Files,
    // Program Files (x86) or the per-user Programs folder, or exactly one listed Windows accessory. A
    // program anywhere else (another folder of AppData, a temp folder) is the model's: that includes
    // per-user apps that update through their own Update.exe. Judged on the long form.
    private static string? ProgramRules(string t, Probe probe)
    {
        var inPlace = probe.Accessories.Contains(t, StringComparer.OrdinalIgnoreCase)
            || probe.Roots.Any(r => t.StartsWith(r.TrimEnd('\\') + "\\", StringComparison.OrdinalIgnoreCase));
        return inPlace ? null : "not in Program Files, the per-user Programs folder or a listed Windows accessory";
    }

    /// <summary>The test-only places (<c>FRIDAY_TEST_PLACES</c>) a host may honour: only folders that lie
    /// inside the same temporary test root as a test menu folder (<c>FRIDAY_TEST_APP_DIRS</c>), where a
    /// test root is a folder whose name starts with <c>friday-test-</c> that holds a test menu folder, and
    /// never one under a forbidden folder (the Windows or a Program Files folder) or a drive root. On a
    /// normal PC (no such root) nothing is honoured, so the override can widen nothing.</summary>
    public static List<string> TestPlaces(IEnumerable<string> places, IEnumerable<string> appDirs, IEnumerable<string> forbidden)
    {
        static string Norm(string p) => p.Trim().TrimEnd('\\');
        static bool Inside(string p, string root) =>
            p.StartsWith(root + "\\", StringComparison.OrdinalIgnoreCase) || string.Equals(p, root, StringComparison.OrdinalIgnoreCase);
        var roots = new List<string>();
        foreach (var dir in appDirs.Select(Norm))
        {
            var segs = dir.Split('\\');
            for (var i = 1; i < segs.Length; i++)
                if (segs[i].StartsWith("friday-test-", StringComparison.OrdinalIgnoreCase)) { roots.Add(string.Join('\\', segs.Take(i + 1))); break; }
        }
        var bad = forbidden.Where(f => f.Length > 0).Select(Norm).ToList();
        var accepted = new List<string>();
        foreach (var place in places.Select(Norm).Where(p => p.Length > 3))
        {
            var segs = place.Split('\\');
            if (segs.Any(x => x is ".." or ".") || segs.Length < 2 || place.Contains('%')) continue;
            if (!roots.Any(r => Inside(place, r))) continue;
            if (bad.Any(b => Inside(place, b) || Inside(b, place))) continue;
            accepted.Add(place);
        }
        return accepted;
    }

    /// <summary>The program for a name: every shortcut called that (the same name in the all-users and
    /// the per-user menu, in any folder) must be eligible and name the same program. One that is not,
    /// or one that names another program, makes the name no row at all: the person (or the model) must
    /// say which.</summary>
    public static string? OneTarget(IEnumerable<ShortcutFacts> sameName, Probe probe)
    {
        string? target = null;
        var any = false;
        foreach (var f in sameName)
        {
            any = true;
            if (Reject(f, probe) is not null) return null;
            // Compared and started as the long form (the same program under a short and a long name is one).
            var started = Start(f.Target, probe);
            if (target is not null && !string.Equals(target, started, StringComparison.OrdinalIgnoreCase)) return null;
            target ??= started;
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
