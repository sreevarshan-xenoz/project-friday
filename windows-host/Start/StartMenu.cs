using System.Runtime.Versioning;
using System.Text.Json;
using WindowsHost.Actions;
using WindowsHost.IPC;
using WindowsHost.Win32;

namespace WindowsHost.Start;

/// <summary>One Start menu program the exact open may start.</summary>
public sealed record StartApp(string Name, string Key, string Target);

/// <summary>
/// The host's ONLY reader of Start menu shortcuts for the exact open (the daemon reads none): it
/// lists the shortcuts that pass <see cref="StartEligibility"/> and starts one after reading it
/// again. The folders are the all-users and the per-user Programs folders; for TESTS only,
/// <c>FRIDAY_TEST_APP_DIRS</c> (folders separated by the platform's path separator, set in the
/// host's own environment) replaces them, so a test never reads or starts a program from a
/// machine's own menu. Links and junctions are not followed; a menu is read to at most
/// <see cref="StartEligibility.MaxShortcuts"/> shortcuts, <see cref="StartEligibility.MaxDepth"/>
/// folders deep, and a shortcut file over <see cref="StartEligibility.MaxShortcutBytes"/> is
/// unreadable (so a name it has is no row).
/// </summary>
[SupportedOSPlatform("windows")]
public static class StartMenu
{
    public static List<string> Folders()
    {
        var test = Environment.GetEnvironmentVariable("FRIDAY_TEST_APP_DIRS");
        if (!string.IsNullOrWhiteSpace(test))
            return test.Split(Path.PathSeparator, StringSplitOptions.RemoveEmptyEntries).ToList();
        return new[]
        {
            Environment.GetFolderPath(Environment.SpecialFolder.CommonPrograms),
            Environment.GetFolderPath(Environment.SpecialFolder.Programs),
        }.Where(f => f.Length > 0).ToList();
    }

    private static bool IsFixedDrive(char letter)
    {
        try { return new DriveInfo(letter.ToString()).DriveType == DriveType.Fixed; }
        catch (Exception e) when (e is ArgumentException or IOException) { return false; }
    }

    /// <summary>Every shortcut file: path, last write and size. No file is opened here.</summary>
    private static List<(string Path, long Ticks, long Length)> Files(List<string> folders)
    {
        var files = new List<(string, long, long)>();
        void Walk(string dir, int depth)
        {
            if (files.Count >= StartEligibility.MaxShortcuts) return;
            IEnumerable<FileSystemInfo> entries;
            try { entries = new DirectoryInfo(dir).EnumerateFileSystemInfos().ToList(); }
            catch (Exception e) when (e is UnauthorizedAccessException or IOException) { return; }
            foreach (var e in entries)
            {
                // Links and junctions are never followed.
                if ((e.Attributes & FileAttributes.ReparsePoint) != 0) continue;
                if (e is DirectoryInfo d)
                {
                    if (depth < StartEligibility.MaxDepth) Walk(d.FullName, depth + 1);
                }
                else if (e is FileInfo f && f.Extension.Equals(".lnk", StringComparison.OrdinalIgnoreCase)
                    && files.Count < StartEligibility.MaxShortcuts)
                {
                    files.Add((f.FullName, f.LastWriteTimeUtc.Ticks, f.Length));
                }
            }
        }
        foreach (var folder in folders)
            if (Directory.Exists(folder)) Walk(folder, 0);
        return files;
    }

    /// <summary>The target and arguments Windows resolves for one shortcut file, and the run-as-administrator
    /// flag from its header. Anything unreadable is <c>Unreadable</c>.</summary>
    private static ShortcutFacts Read(string path, long length, dynamic shell)
    {
        var name = Path.GetFileNameWithoutExtension(path);
        if (length > StartEligibility.MaxShortcutBytes || length < 76) return new ShortcutFacts(name, "", "", false, true);
        try
        {
            var head = new byte[24];
            using (var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                if (fs.Read(head, 0, head.Length) != head.Length) return new ShortcutFacts(name, "", "", false, true);
            // The Shell Link header: size 0x4C, then the link's class id; the flags follow at 20.
            if (BitConverter.ToUInt32(head, 0) != 0x4C || head[4] != 0x01 || head[5] != 0x14 || head[6] != 0x02)
                return new ShortcutFacts(name, "", "", false, true);
            var flags = BitConverter.ToUInt32(head, 20);
            var link = shell.CreateShortcut(path);
            string target = link.TargetPath ?? "";
            string args = link.Arguments ?? "";
            // What Windows really resolves: environment variables are expanded, and a name that still
            // holds a percent sign is judged (and refused) as it stands.
            return new ShortcutFacts(name, Environment.ExpandEnvironmentVariables(target), args, (flags & 0x2000) != 0);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Runtime.InteropServices.COMException
            or InvalidCastException or Microsoft.CSharp.RuntimeBinder.RuntimeBinderException)
        {
            return new ShortcutFacts(name, "", "", false, true);
        }
    }

    private static List<StartApp> Build(IEnumerable<(string Path, long Ticks, long Length)> files)
    {
        var shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell")!)!;
        var facts = files.Select(f => Read(f.Path, f.Length, shell)).ToList();
        return facts.GroupBy(f => f.Name, StringComparer.OrdinalIgnoreCase)
            .Select(g => (g.First().Name, Target: StartEligibility.OneTarget(g, IsFixedDrive, File.Exists)))
            .Where(x => x.Target is not null)
            .Select(x => new StartApp(x.Name, StartEligibility.KeyOf(x.Name, x.Target!), x.Target!))
            .OrderBy(a => a.Name, StringComparer.OrdinalIgnoreCase)
            .ToList();
    }

    private static readonly object Gate = new();
    private static string _stamp = "";
    private static List<StartApp> _apps = new();

    /// <summary>The programs the menu lists now. The listing (names, times and sizes) is made on
    /// every call; the shortcuts are read only when it differs from the last one, and never while
    /// the newest change is under two seconds old (two changes inside one timestamp tick).</summary>
    public static List<StartApp> Apps()
    {
        var files = Files(Folders());
        var stamp = string.Join('\n', files.OrderBy(f => f.Path, StringComparer.Ordinal).Select(f => $"{f.Path}|{f.Ticks}|{f.Length}"))
            + "\n" + string.Join(';', Folders());
        var newest = files.Count == 0 ? 0 : files.Max(f => f.Ticks);
        var settled = newest == 0 || DateTime.UtcNow.Ticks - newest >= TimeSpan.FromSeconds(2).Ticks;
        lock (Gate)
        {
            if (settled && stamp == _stamp) return _apps;
            var apps = Build(files);
            if (settled) { _stamp = stamp; _apps = apps; }
            return apps;
        }
    }

    /// <summary>The program a name means as the menu reads NOW (only the shortcuts with that name are
    /// read), or <c>null</c>.</summary>
    public static StartApp? Reread(string name)
    {
        var files = Files(Folders()).Where(f => Path.GetFileNameWithoutExtension(f.Path).Equals(name, StringComparison.OrdinalIgnoreCase));
        return Build(files).FirstOrDefault();
    }

    /// <summary>Why a start is refused, or <c>null</c> and the program to start: the shortcut is read
    /// again, every rule is applied to what was just read, and name, program and key must equal what
    /// was asked for.</summary>
    public static (string? Refusal, StartApp? App) Check(string name, string key, string target)
    {
        var now = Reread(name);
        if (now is null) return ("StartChanged", null);
        if (!StartEligibility.Same(name, key, target, now.Name, now.Target)) return ("StartChanged", null);
        return (null, now);
    }
}

[SupportedOSPlatform("windows")]
public class StartAppsHandler : IActionHandler
{
    public string Intent => "windows.startapps";

    public BridgeResponse Handle(JsonElement payload, WindowRegistry registry)
    {
        var apps = StartMenu.Apps().Select(a => new { name = a.Name, key = a.Key, target = a.Target });
        return new BridgeResponse { Ok = true, Output = Serde.ToElement(new { apps }) };
    }
}

[SupportedOSPlatform("windows")]
public class OpenStartHandler : IActionHandler
{
    public string Intent => "windows.openstart";

    public BridgeResponse Handle(JsonElement payload, WindowRegistry registry)
    {
        string Text(string k) => payload.TryGetProperty(k, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";
        var (refusal, app) = StartMenu.Check(Text("name"), Text("key"), Text("target"));
        if (refusal is not null || app is null)
            return new BridgeResponse { Ok = false, Error = refusal ?? "StartChanged" };
        // Started as the program it is, with no arguments and no shell; the answer is only that it was
        // asked to start (seeing its window is another feature).
        using var process = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(app.Target)
        {
            UseShellExecute = false,
            WorkingDirectory = Path.GetDirectoryName(app.Target) ?? "",
        });
        return new BridgeResponse { Ok = true, Output = Serde.ToElement(new { started = app.Name }) };
    }
}
