using System.Runtime.InteropServices;
using FridayTray.Core;

namespace FridayTray;

/// <summary>
/// The low-level mouse and keyboard hook of pause-on-touch. It is installed only while <see cref="TouchPause"/> wants it
/// (FRIDAY is driving an app for a task you asked for) and removed right after. It never changes or swallows an event
/// (it always calls the next hook), reads only whether an event is a press or a move, where the pointer is, and the
/// injected flag that tells FRIDAY's own input (SendInput and the like) from a person's; no key code is read, kept or logged.
/// The hook runs on the tray's UI thread, so a slow handler would slow every key and click: it only asks the rule.
/// </summary>
internal sealed class TouchHook : IDisposable
{
    private IntPtr _mouse, _keyboard;
    // Held in fields: the native side keeps only a pointer to them.
    private readonly Native.HookProc _mouseProc, _keyboardProc;

    /// <summary>Kind, injected, x, y.</summary>
    public event Action<TouchKind, bool, int, int>? Input;

    public TouchHook()
    {
        _mouseProc = MouseProc;
        _keyboardProc = KeyboardProc;
    }

    public bool Installed => _mouse != IntPtr.Zero || _keyboard != IntPtr.Zero;

    public void Install()
    {
        if (Installed)
            return;
        var module = Native.GetModuleHandleW(null);
        _mouse = Native.SetWindowsHookExW(Native.WH_MOUSE_LL, Marshal.GetFunctionPointerForDelegate(_mouseProc), module, 0);
        _keyboard = Native.SetWindowsHookExW(Native.WH_KEYBOARD_LL, Marshal.GetFunctionPointerForDelegate(_keyboardProc), module, 0);
    }

    public void Remove()
    {
        if (_mouse != IntPtr.Zero)
            Native.UnhookWindowsHookEx(_mouse);
        if (_keyboard != IntPtr.Zero)
            Native.UnhookWindowsHookEx(_keyboard);
        _mouse = _keyboard = IntPtr.Zero;
    }

    private IntPtr MouseProc(int code, IntPtr wParam, IntPtr lParam)
    {
        if (code >= 0)
        {
            var msg = (int)wParam;
            TouchKind? kind = msg switch
            {
                Native.WM_MOUSEMOVE => TouchKind.Move,
                Native.WM_LBUTTONDOWN or Native.WM_RBUTTONDOWN or Native.WM_MBUTTONDOWN or Native.WM_MOUSEWHEEL or Native.WM_XBUTTONDOWN => TouchKind.Press,
                _ => null,
            };
            if (kind is { } k)
            {
                var s = Marshal.PtrToStructure<Native.MSLLHOOKSTRUCT>(lParam);
                Input?.Invoke(k, (s.Flags & (Native.LLMHF_INJECTED | Native.LLMHF_LOWER_IL_INJECTED)) != 0, s.X, s.Y);
            }
        }
        return Native.CallNextHookEx(IntPtr.Zero, code, wParam, lParam);
    }

    private IntPtr KeyboardProc(int code, IntPtr wParam, IntPtr lParam)
    {
        if (code >= 0 && ((int)wParam is Native.WM_KEYDOWN or Native.WM_SYSKEYDOWN))
        {
            var s = Marshal.PtrToStructure<Native.KBDLLHOOKSTRUCT>(lParam);
            Input?.Invoke(TouchKind.Press, (s.Flags & (Native.LLKHF_INJECTED | Native.LLKHF_LOWER_IL_INJECTED)) != 0, 0, 0);
        }
        return Native.CallNextHookEx(IntPtr.Zero, code, wParam, lParam);
    }

    public void Dispose() => Remove();
}
