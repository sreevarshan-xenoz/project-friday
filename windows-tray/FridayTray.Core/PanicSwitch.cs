namespace FridayTray.Core;

/// <summary>
/// The panic switch is the <c>panic</c> marker in the state folder, written by
/// <c>friday-ctl panic on</c> and removed by <c>panic off</c>; the daemon and
/// everything that goes out check it. The tray keeps the daemon stopped while
/// it is there, since the daemon runs the agents and standing tasks.
/// </summary>
public static class PanicSwitch
{
    public enum Step { None, StopDaemon, StartDaemon }

    public static string Marker(Paths paths) => Path.Combine(paths.StateDir, "panic");

    public static bool On(Paths paths) => File.Exists(Marker(paths));

    /// <summary>
    /// What the tray does on its next tick: stop a running daemon while panic is
    /// on, and start it again once panic is off, if panic is what stopped it.
    /// </summary>
    public static Step Decide(bool panicOn, bool daemonRunning, bool stoppedByPanic) =>
        panicOn && daemonRunning ? Step.StopDaemon
        : !panicOn && stoppedByPanic ? Step.StartDaemon
        : Step.None;
}
