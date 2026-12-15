using System.Runtime.Versioning;
using System.Text.Json;
using WindowsHost.IPC;
using WindowsHost.UIAutomation;
using WindowsHost.Win32;

namespace WindowsHost.Actions;

// The three reads behind "show me where" and "point at one control and ask".
// All read-only: no input is sent, nothing is changed. One ElementFinder serves
// the three, because a locate refers to the controls the last listing returned.

/// <summary>windows.ui_controls {}: the interactive controls of the window in front.</summary>
[SupportedOSPlatform("windows")]
public class UiControlsHandler(ElementFinder finder) : IActionHandler
{
    public string Intent => "windows.ui_controls";

    public BridgeResponse Handle(JsonElement payload, WindowRegistry registry) => finder.Controls();
}

/// <summary>windows.ui_locate {id}: where one of the listed controls is now.</summary>
[SupportedOSPlatform("windows")]
public class UiLocateHandler(ElementFinder finder) : IActionHandler
{
    public string Intent => "windows.ui_locate";

    public BridgeResponse Handle(JsonElement payload, WindowRegistry registry) =>
        finder.LocateById(payload.GetProperty("id").GetString() ?? "");
}

/// <summary>windows.ui_at_point {x, y, focused}: the control at a screen point, or the focused one.</summary>
[SupportedOSPlatform("windows")]
public class UiAtPointHandler(ElementFinder finder) : IActionHandler
{
    public string Intent => "windows.ui_at_point";

    public BridgeResponse Handle(JsonElement payload, WindowRegistry registry) =>
        finder.AtPoint(
            payload.GetProperty("x").GetInt32(),
            payload.GetProperty("y").GetInt32(),
            payload.TryGetProperty("focused", out var f) && f.ValueKind == JsonValueKind.True);
}
