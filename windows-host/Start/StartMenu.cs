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
/// machine's own menu (and <c>FRIDAY_TEST_PLACES</c> replaces the places a program may live in, also
/// for tests only: it is honoured only for folders inside the temporary test root, a folder named
/// <c>friday-test-*</c>, that holds a <c>FRIDAY_TEST_APP_DIRS</c> folder; see
/// <see cref="StartEligibility.TestPlaces"/>, so on a normal PC it can widen nothing). Links and
/// junctions are not followed in the menu or in a target's path; a menu with more than
/// <see cref="StartEligibility.MaxShortcuts"/> shortcuts, or a shortcut in a folder deeper than
/// <see cref="StartEligibility.MaxDepth"/>, gives NO rows (a cut-off list could hide a duplicate; a
/// folder this user cannot read is skipped),
/// and a shortcut file over <see cref="StartEligibility.MaxShortcutBytes"/> is unreadable (so a
/// name it has is no row).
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

    private static bool Testing() => !string.IsNullOrWhiteSpace(Environment.GetEnvironmentVariable("FRIDAY_TEST_APP_DIRS"));

    /// <summary>What a part of a path is, looked at without following it: a reparse point (junction,
    /// symbolic link, app execution alias) is a link whatever it points to.</summary>
    private static PathPart PartOf(string path)
    {
        try
        {
            var attrs = File.GetAttributes(path);
            return (attrs & FileAttributes.ReparsePoint) != 0 ? PathPart.Link : PathPart.Plain;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            return PathPart.Missing;
        }
    }

    /// <summary>Where a program may live: from Windows' known folders (not from environment variables).</summary>
    private static Probe MakeProbe()
    {
        IReadOnlyList<string> roots;
        IReadOnlySet<string> accessories;
        string Known(Environment.SpecialFolder f) => Environment.GetFolderPath(f);
        var testPlaces = Environment.GetEnvironmentVariable("FRIDAY_TEST_PLACES");
        List<string>? test = null;
        if (Testing() && !string.IsNullOrWhiteSpace(testPlaces))
        {
            test = StartEligibility.TestPlaces(
                testPlaces.Split(Path.PathSeparator, StringSplitOptions.RemoveEmptyEntries), Folders(),
                [Known(Environment.SpecialFolder.Windows), Known(Environment.SpecialFolder.ProgramFiles),
                 Known(Environment.SpecialFolder.ProgramFilesX86)]);
        }
        if (test is { Count: > 0 })
        {
            roots = test;
            accessories = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        }
        else
        {
            var local = Known(Environment.SpecialFolder.LocalApplicationData);
            roots = new[]
            {
                Known(Environment.SpecialFolder.ProgramFiles),
                Known(Environment.SpecialFolder.ProgramFilesX86),
                local.Length > 0 ? Path.Combine(local, "Programs") : "",
            }.Where(r => r.Length > 0 && !r.Contains('%')).ToList();
            var windows = Known(Environment.SpecialFolder.Windows);
            accessories = windows.Length == 0
                ? new HashSet<string>()
                : new HashSet<string>(StartEligibility.AccessoryFiles.Select(a => Path.Combine(windows, a)), StringComparer.OrdinalIgnoreCase);
        }
        return new Probe(IsFixedDrive, PartOf, File.Exists, roots, accessories, LongFormOf);
    }

    [System.Runtime.InteropServices.DllImport("kernel32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode, SetLastError = true)]
    private static extern uint GetLongPathNameW(string shortPath, System.Text.StringBuilder longPath, uint size);

    /// <summary>The long form of a path (short 8.3 names expanded), or null when Windows cannot give one.
    /// Called only after the text rules and the part-by-part link look: the path is a plain local one.</summary>
    private static string? LongFormOf(string path)
    {
        var sb = new System.Text.StringBuilder(1024);
        var n = GetLongPathNameW(path, sb, (uint)sb.Capacity);
        if (n == 0 || n >= sb.Capacity) return null;
        return sb.ToString();
    }

    private static bool IsFixedDrive(char letter)
    {
        try { return new DriveInfo(letter.ToString()).DriveType == DriveType.Fixed; }
        catch (Exception e) when (e is ArgumentException or IOException) { return false; }
    }

    private static bool HoldsShortcut(string dir)
    {
        try { return Directory.EnumerateFiles(dir, "*.lnk", SearchOption.AllDirectories).Any(); }
        catch (Exception e) when (e is UnauthorizedAccessException or IOException) { return false; }
    }

    /// <summary>Every shortcut file: path, last write and size. No file is opened here. When there are
    /// more shortcuts, or deeper folders, than the limits allow, <c>Complete</c> is false: a duplicate
    /// of a name could be in what was not read, so the caller lists nothing.</summary>
    private static (List<(string Path, long Ticks, long Length)> Files, bool Complete) Files(List<string> folders)
    {
        var files = new List<(string, long, long)>();
        var complete = true;
        void Walk(string dir, int depth)
        {
            IEnumerable<FileSystemInfo> entries;
            try { entries = new DirectoryInfo(dir).EnumerateFileSystemInfos().ToList(); }
            // A folder this user cannot read is skipped: the person does not see it in the menu either, and one
            // odd folder must not switch the feature off for the whole PC.
            catch (Exception e) when (e is UnauthorizedAccessException or IOException) { return; }
            foreach (var e in entries)
            {
                // Links and junctions are never followed.
                if ((e.Attributes & FileAttributes.ReparsePoint) != 0) continue;
                if (e is DirectoryInfo d)
                {
                    if (depth < StartEligibility.MaxDepth) Walk(d.FullName, depth + 1);
                    // Too deep to read: it counts only if it holds a shortcut (a duplicate could hide there).
                    else if (HoldsShortcut(d.FullName)) complete = false;
                }
                else if (e is FileInfo f && f.Extension.Equals(".lnk", StringComparison.OrdinalIgnoreCase))
                {
                    if (files.Count < StartEligibility.MaxShortcuts) files.Add((f.FullName, f.LastWriteTimeUtc.Ticks, f.Length));
                    else complete = false;
                }
            }
        }
        foreach (var folder in folders)
            if (Directory.Exists(folder)) Walk(folder, 0);
        return (files, complete);
    }

    private const uint HasDarwinId = 0x1000, RunAsUser = 0x2000, RunWithShimLayer = 0x20000;

    private static byte[]? ReadAll(Stream s, long length)
    {
        var bytes = new byte[length];
        var off = 0;
        while (off < bytes.Length)
        {
            var n = s.Read(bytes, off, bytes.Length - off);
            if (n <= 0) return null;
            off += n;
        }
        return bytes;
    }

    /// <summary>Whether the shortcut's LinkInfo says its target is on a network location (flag bit 1 of the
    /// LinkInfo flags), read from the bytes before the shell object ever opens the file. Bounds-checked; a
    /// LinkInfo that cannot be read this way counts as a network one.</summary>
    private static bool PointsAtNetwork(byte[] b, uint linkFlags)
    {
        if ((linkFlags & 0x2) == 0) return false;                       // no LinkInfo
        long off = 0x4C;
        if ((linkFlags & 0x1) != 0)                                      // an item id list comes first
        {
            if (b.Length < off + 2) return true;
            off += 2 + BitConverter.ToUInt16(b, (int)off);
        }
        if (b.Length < off + 12) return true;
        return (BitConverter.ToUInt32(b, (int)off + 8) & 0x2) != 0;     // CommonNetworkRelativeLinkAndPathSuffix
    }

    private static (string Target, string Args)? ViaShell(string path, dynamic shell)
    {
        try
        {
            var link = shell.CreateShortcut(path);
            string target = link.TargetPath ?? "";
            string args = link.Arguments ?? "";
            // What Windows really resolves: environment variables are expanded, and a name that still
            // holds a percent sign is judged (and refused) as it stands.
            return (Environment.ExpandEnvironmentVariables(target), args);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Runtime.InteropServices.COMException
            or InvalidCastException or Microsoft.CSharp.RuntimeBinder.RuntimeBinderException)
        {
            return null;
        }
    }

    /// <summary>The target and arguments Windows resolves for one shortcut file. The header's flags are read
    /// FIRST, and an advertised (Windows Installer) shortcut, one that runs as another user, or one with a
    /// compatibility shim is refused before the shell object ever opens it. The file is held open without
    /// write sharing for the whole read, so the header and the shell see the same bytes; if the shell
    /// cannot open it while it is held, it opens it alone and the bytes must be the same after as before.
    /// Anything unreadable is <c>Unreadable</c>.</summary>
    private static ShortcutFacts Read(string path, long length, dynamic shell)
    {
        var name = Path.GetFileNameWithoutExtension(path);
        var unreadable = new ShortcutFacts(name, "", "", false, true);
        if (length > StartEligibility.MaxShortcutBytes || length < 76) return unreadable;
        try
        {
            byte[]? first;
            (string Target, string Args)? read;
            using (var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read))
            {
                first = ReadAll(fs, fs.Length > StartEligibility.MaxShortcutBytes ? 0 : fs.Length);
                if (first is null || first.Length < 76) return unreadable;
                // The Shell Link header: size 0x4C, then the link's class id; the flags follow at 20.
                if (BitConverter.ToUInt32(first, 0) != 0x4C
                    || !first.AsSpan(4, 16).SequenceEqual(new byte[] { 0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46 }))
                    return unreadable;
                var flags = BitConverter.ToUInt32(first, 20);
                if (PointsAtNetwork(first, flags)) return unreadable;
                if ((flags & (HasDarwinId | RunAsUser | RunWithShimLayer)) != 0)
                    return new ShortcutFacts(name, "", "", (flags & (RunAsUser | RunWithShimLayer)) != 0, false, (flags & HasDarwinId) != 0);
                read = ViaShell(path, shell);
            }
            if (read is null)
            {
                // The shell could not open it while it was held. It is not held again here: the same sharing
                // (no writers) is what stopped it the first time, and one that allowed writers would not stop
                // a writer anyway. So it opens the file alone, and the bytes must be the same after as before.
                read = ViaShell(path, shell);
                if (read is null) return unreadable;
                using var again = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read);
                var second = ReadAll(again, again.Length > StartEligibility.MaxShortcutBytes ? 0 : again.Length);
                if (second is null || !second.AsSpan().SequenceEqual(first)) return unreadable;
            }
            return new ShortcutFacts(name, read.Value.Target, read.Value.Args, false);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return unreadable;
        }
    }

    private static List<StartApp> Build(IEnumerable<(string Path, long Ticks, long Length)> files)
    {
        var shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell")!)!;
        try
        {
            var probe = MakeProbe();
            var facts = files.Select(f => Read(f.Path, f.Length, shell)).ToList();
            return facts.GroupBy(f => f.Name, StringComparer.OrdinalIgnoreCase)
                .Select(g => (g.First().Name, Target: StartEligibility.OneTarget(g, probe)))
                .Where(x => x.Target is not null)
                .Select(x => new StartApp(x.Name, StartEligibility.KeyOf(x.Name, x.Target!), x.Target!))
                .OrderBy(a => a.Name, StringComparer.OrdinalIgnoreCase)
                .ToList();
        }
        finally { System.Runtime.InteropServices.Marshal.ReleaseComObject(shell); }
    }

    private static readonly object Gate = new();
    private static string _stamp = "";
    private static List<StartApp> _apps = new();

    /// <summary>The programs the menu lists now. The listing (names, times and sizes) is made on
    /// every call; the shortcuts are read only when it differs from the last one, and never while
    /// the newest change is under two seconds old (two changes inside one timestamp tick).</summary>
    public static List<StartApp> Apps()
    {
        var (files, complete) = Files(Folders());
        // A cut-off menu gives no rows: what was not read could hold a second shortcut of a name.
        if (!complete) return new List<StartApp>();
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
        var (all, complete) = Files(Folders());
        if (!complete) return null;
        var files = all.Where(f => Path.GetFileNameWithoutExtension(f.Path).Equals(name, StringComparison.OrdinalIgnoreCase));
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
        // The window watch (I13), when the daemon asked for one: subscribed and its baseline taken
        // BEFORE the program starts, so a window it opens cannot be missed or counted from before.
        var watchId = Text("watch");
        var bound = TimeSpan.FromMilliseconds(payload.TryGetProperty("bound_ms", out var b) && b.TryGetInt32(out var ms)
            ? Math.Clamp(ms, 100, 10_000) : 8_000);
        var watch = watchId.Length == 0 ? null : WindowWatch.Begin(watchId, app.Target, bound);
        // Started as the program it is, with no arguments and no shell; the answer is only that it was
        // asked to start (the window is a second verb, `watchwindow`, on its own connection).
        try
        {
            // The handle goes to the watch, which keeps it until it ends (its id cannot be reused meanwhile).
            var process = System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(app.Target)
            {
                UseShellExecute = false,
                WorkingDirectory = Path.GetDirectoryName(app.Target) ?? "",
            });
            if (watch is not null)
            {
                if (process is null) watch.Cancel();
                else watch.Started(process);
            }
            else process?.Dispose();
        }
        catch
        {
            watch?.Cancel();
            throw;
        }
        return new BridgeResponse { Ok = true, Output = Serde.ToElement(new { started = app.Name, watching = watch is not null }) };
    }
}
