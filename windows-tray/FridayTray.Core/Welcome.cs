namespace FridayTray.Core;

/// <summary>
/// The first-run welcome: shown once, on the first launch, and again from the
/// tray menu whenever the person wants it.
/// </summary>
public static class Welcome
{
    private static string Marker(Paths paths) => Path.Combine(paths.StateDir, "welcomed");

    public static bool Pending(Paths paths) => !File.Exists(Marker(paths));

    public enum Notice { None, KeyTaken, NoHotkeys, Running }

    /// <summary>
    /// What the tray says when it has started: a notice (a key taken by another program
    /// comes first, then no hotkey at all, then "running" once the welcome has been
    /// seen), and whether the welcome opens. A taken key doesn't hide the welcome: it
    /// shows the key that is in use instead.
    /// </summary>
    public static (Notice Notice, bool ShowWelcome) AtStart(bool keyTaken, bool askKeyRegistered, bool welcomePending) =>
        (keyTaken ? Notice.KeyTaken : !askKeyRegistered ? Notice.NoHotkeys : welcomePending ? Notice.None : Notice.Running,
            welcomePending);

    public static void MarkShown(Paths paths)
    {
        Directory.CreateDirectory(paths.StateDir);
        File.WriteAllText(Marker(paths), "");
    }
}
