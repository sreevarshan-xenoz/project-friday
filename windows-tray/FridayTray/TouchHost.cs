using FridayTray.Core;

namespace FridayTray;

/// <summary>
/// The tray's "you touch it, it pauses" (switch: pause-on-touch, off until turned on in Settings). On the status tick it asks
/// the rule (<see cref="TouchPause"/>) whether a task is driving an app (the daemon's <c>driving</c> file) with the switch on,
/// and installs the input hook only then; a real press or a pointer that travels pauses the goal
/// (<c>friday-ctl pause</c>), says so once, and takes the hook out. Nothing is installed, read or logged the rest of the time.
/// </summary>
internal sealed class TouchHost : IDisposable
{
    private readonly Install _install;
    private readonly Action<string> _say;
    private readonly TouchPause _rule = new();
    private readonly TouchHook _hook = new();

    public TouchHost(Install install, Action<string> say)
    {
        _install = install;
        _say = say;
        _hook.Input += OnInput;
    }

    /// <summary>The hook is in (the VM checks this).</summary>
    public bool HookInstalled => _hook.Installed;

    /// <summary>From the tray's status tick.</summary>
    public void Check()
    {
        var p = _install.Paths;
        var marker = TouchPause.MarkerFile(p);
        // Off is the common case: one file check, nothing else read.
        var on = File.Exists(TouchPause.FlagFile(p)) && TouchPause.IsOn(EnvFile.Load(p.EnvFile), flagExists: true);
        var driving = on && File.Exists(marker) && TouchPause.Driving(File.GetLastWriteTimeUtc(marker), DateTime.UtcNow);
        _rule.Update(on, driving, Environment.TickCount64);
        Sync();
    }

    private void Sync()
    {
        var was = _hook.Installed;
        if (_rule.WantsHook)
            _hook.Install();
        else
            _hook.Remove();
        if (was != _hook.Installed)
            Log(_hook.Installed ? "FRIDAY is driving: watching for your input (hook in)" : "hook out");
    }

    private void OnInput(TouchKind kind, bool injected, int x, int y)
    {
        if (!_rule.Touch(kind, injected, x, y, Environment.TickCount64))
            return;
        Sync();
        Log("a real touch while FRIDAY drives: pausing the goal, hook removed");
        _ = Ctl.RunAsync(_install, ["pause"], TimeSpan.FromSeconds(10));
        _say(TouchPause.Notice);
    }

    private void Log(string line)
    {
        try
        {
            Directory.CreateDirectory(_install.Paths.LogDir);
            File.AppendAllText(Path.Combine(_install.Paths.LogDir, "friday-tray.log"), $"[{DateTime.UtcNow:O}] [touch] {line}{Environment.NewLine}");
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
        }
    }

    public void Dispose() => _hook.Dispose();
}
