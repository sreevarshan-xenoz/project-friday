using FridayTray.Core;

namespace FridayTray;

/// <summary>
/// System-wide hotkeys. Each action tries the Windows key first (the same
/// keys as Super on Linux) and falls back to Ctrl+Alt if another program
/// already owns it; a key the person picked in Settings goes first.
/// <see cref="Labels"/> says which ones were actually taken.
/// </summary>
internal sealed class Hotkeys : NativeWindow, IDisposable
{
    private readonly Dictionary<int, AskKind> _ids = new();
    private readonly Action<TimeSpan>? _delay;
    public Dictionary<AskKind, string> Labels { get; } = new();

    public event Action<AskKind>? Pressed;

    /// <summary>When the hotkey being handled was pressed (the message's own time, not when this program got to it).</summary>
    public uint PressMs { get; private set; }

    /// <summary>The clipboard changed (once <see cref="WatchClipboard"/> is on).</summary>
    public event Action? ClipboardChanged;

    public void WatchClipboard() => Native.AddClipboardFormatListener(Handle);

    public Hotkeys(Action<TimeSpan>? delay = null)
    {
        _delay = delay;
        CreateHandle(new CreateParams());
    }

    public void RegisterAll(IReadOnlyDictionary<string, string> env)
    {
        foreach (var kind in new[] { AskKind.Plain, AskKind.Selection, AskKind.Screen })
            Register(kind, HotkeyChords.Choices(env, kind));
    }

    /// <summary>Settings' chord picker: tries just <paramref name="chord"/> now; the old key stays if it is taken.</summary>
    public bool Rebind(AskKind kind, Chord chord)
    {
        if (!HotkeyChords.Valid(chord))
            return false;
        var id = (int)kind + 1;
        if (Labels.TryGetValue(kind, out var current) && current == chord.Label)
            return true;
        Native.UnregisterHotKey(Handle, id);
        if (Native.RegisterHotKey(Handle, id, chord.Mods | Native.MOD_NOREPEAT, chord.Key))
        {
            _ids[id] = kind;
            Labels[kind] = chord.Label;
            return true;
        }
        // Put back what worked before.
        var back = Labels.ContainsKey(kind) && HotkeyChords.TryParse(Labels[kind], out var old)
            && Native.RegisterHotKey(Handle, id, old.Mods | Native.MOD_NOREPEAT, old.Key);
        if (!back)
        {
            _ids.Remove(id);
            Labels.Remove(kind);
        }
        return false;
    }

    private void Register(AskKind kind, IReadOnlyList<Chord> choices)
    {
        var id = (int)kind + 1;
        var (ok, chosen) = HotkeyRegistration.RegisterWithRetry(
            choices,
            c => Native.RegisterHotKey(Handle, id, c.Mods | Native.MOD_NOREPEAT, c.Key),
            delay: _delay);

        if (ok)
        {
            _ids[id] = kind;
            Labels[kind] = chosen.Label;
        }
    }

    protected override void WndProc(ref Message m)
    {
        if (m.Msg == Native.WM_HOTKEY && _ids.TryGetValue((int)m.WParam, out var kind))
        {
            PressMs = unchecked((uint)Native.GetMessageTime());
            Pressed?.Invoke(kind);
        }
        else if (m.Msg == Native.WM_CLIPBOARDUPDATE)
            ClipboardChanged?.Invoke();
        base.WndProc(ref m);
    }

    public void Dispose()
    {
        foreach (var id in _ids.Keys)
            Native.UnregisterHotKey(Handle, id);
        DestroyHandle();
    }
}
