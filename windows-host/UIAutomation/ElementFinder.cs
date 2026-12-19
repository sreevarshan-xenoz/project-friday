using System.Diagnostics;
using System.Runtime.Versioning;
using System.Windows;
using System.Windows.Automation;
using WindowsHost.IPC;
using WindowsHost.Win32;

namespace WindowsHost.UIAutomation;

/// <summary>
/// UI Automation reads for "show me where" and "point at one control and ask":
/// the interactive controls of the window in front (and only it: never another
/// window, never the desktop), where one of them is now, and the control at a
/// screen point. Read-only: nothing is clicked, typed or changed, and nothing
/// leaves the host but the answer on the pipe. Which controls, in what order and
/// what is never read lives in <see cref="UiWalk"/>; this is the UI Automation
/// behind it. Places are screen pixels in the host's DPI context (Per-Monitor
/// v2, set in Program).
/// </summary>
[SupportedOSPlatform("windows")]
public sealed class ElementFinder
{
    private readonly UiLimits _limits = new();

    /// <summary>The longest one listing holds the host, in milliseconds.</summary>
    private const int HardMs = 10_000;

    // The last listing: the window it was taken from and its controls by id,
    // so ui_locate can find one again (and tell when the window changed).
    private IntPtr _window;
    private Dictionary<string, IUiNode> _ids = new();

    /// <summary>
    /// The first reads after the host (or an app) starts can fail or come back with a
    /// tree that gave way mid-read: read again, up to this many times in all, a moment apart.
    /// A window that simply does not answer (<see cref="HardMs"/>) is not read again.
    /// </summary>
    internal const int WarmUpReads = 3;
    internal const int WarmUpMs = 600;

    public BridgeResponse Controls()
    {
        var hwnd = ActiveWindow.Foreground();
        if (hwnd == IntPtr.Zero)
            return Fail("WindowNotFound");
        for (var attempt = 1; ; attempt++)
        {
            var (failure, retry, window, list) = ReadControls(hwnd);
            if (failure is not null && !(retry && attempt < WarmUpReads))
                return failure;
            if (failure is null && !(list!.Unsettled && attempt < WarmUpReads))
            {
                _window = hwnd;
                _ids = list!.Controls.ToDictionary(c => c.Id, c => c.Node);
                return new BridgeResponse
                {
                    Ok = true,
                    Output = Serde.ToElement(UiReply.Controls(ActiveWindow.AppName(hwnd), ActiveWindow.TitleOf(hwnd), window!.Bounds, list)),
                };
            }
            Thread.Sleep(WarmUpMs);
        }
    }

    // One read of the window in front. `retry` says a failure is worth another go.
    private (BridgeResponse? Failure, bool Retry, UiaNode? Window, ControlList? List) ReadControls(IntPtr hwnd)
    {
        // The walk runs beside this thread so a window that does not answer (an
        // app starting its accessibility up, a folder of thousands of files) can
        // not hold the host: after HardMs the ask gets "unavailable", the walk is
        // told to stop, and the next ask finds the app warm.
        using var cancel = new CancellationTokenSource();
        var clock = Stopwatch.StartNew();
        var walk = Task.Run(() =>
        {
            var window = Root(hwnd);
            return (Window: window, List: UiWalk.Controls(window, _limits, () => clock.ElapsedMilliseconds, cancel.Token));
        });
        try
        {
            if (!walk.Wait(HardMs))
            {
                cancel.Cancel();
                Console.Error.WriteLine($"[windows-host] ui automation: no answer in {HardMs} ms");
                return (Fail("UIAUnavailable"), false, null, null);
            }
        }
        catch (AggregateException e) when (e.InnerException is ElementNotAvailableException or System.Runtime.InteropServices.COMException or InvalidOperationException or UnauthorizedAccessException)
        {
            return (Unavailable(e.InnerException), true, null, null);
        }
        var (window, list) = walk.Result;
        Console.Error.WriteLine($"[windows-host] ui automation: {list.Controls.Count} controls in {clock.ElapsedMilliseconds} ms{(list.Truncated ? " (cut short)" : "")}{(list.Unsettled ? " (tree not settled)" : "")}");
        return (null, false, window, list);
    }

    public BridgeResponse LocateById(string id)
    {
        var hwnd = ActiveWindow.Foreground();
        // The person went elsewhere (or the window closed) since the listing.
        if (hwnd == IntPtr.Zero || hwnd != _window || !_ids.TryGetValue(id, out var node))
            return Fail("WindowNotFound");
        try
        {
            var area = Root(hwnd).Bounds;
            var live = (UiaNode)node;
            var bounds = live.LiveBounds().Intersect(area);
            return live.LiveOffscreen() || bounds.IsEmpty
                ? Fail("WindowNotFound")
                : new BridgeResponse { Ok = true, Output = Serde.ToElement(UiReply.Place(bounds)) };
        }
        catch (ElementNotAvailableException)
        {
            return Fail("WindowNotFound");
        }
        catch (Exception e) when (e is System.Runtime.InteropServices.COMException or InvalidOperationException or UnauthorizedAccessException)
        {
            return Unavailable(e);
        }
    }

    public BridgeResponse AtPoint(int x, int y, bool focused)
    {
        var hwnd = ActiveWindow.Foreground();
        if (hwnd == IntPtr.Zero)
            return Fail("WindowNotFound");
        try
        {
            var cache = UiaNode.NewCache();
            using var _ = cache.Activate();
            var window = Root(hwnd);
            var element = focused ? AutomationElement.FocusedElement : AutomationElement.FromPoint(new Point(x, y));
            if (element is null)
                return Fail("WindowNotFound");
            var (found, secret) = UiWalk.At(new UiaNode(element, cache), window);
            if (secret)
                return new BridgeResponse { Ok = true, Output = Serde.ToElement(UiReply.Secret()) };
            if (found is null)
                return Fail("WindowNotFound");
            return new BridgeResponse
            {
                Ok = true,
                Output = Serde.ToElement(UiReply.Point(ActiveWindow.AppName(hwnd), ActiveWindow.TitleOf(hwnd), found)),
            };
        }
        catch (ElementNotAvailableException)
        {
            return Fail("WindowNotFound");
        }
        catch (Exception e) when (e is System.Runtime.InteropServices.COMException or InvalidOperationException or UnauthorizedAccessException)
        {
            return Unavailable(e);
        }
    }

    // The window's own element, read with the same cache the walk uses.
    private UiaNode Root(IntPtr hwnd)
    {
        var cache = UiaNode.NewCache();
        using var _ = cache.Activate();
        return new UiaNode(AutomationElement.FromHandle(hwnd), cache);
    }

    // What went wrong goes to the host's own console (an exception's text, never a name from the window).
    private static BridgeResponse Unavailable(Exception e)
    {
        Console.Error.WriteLine($"[windows-host] ui automation: {e.GetType().Name}: {e.Message}");
        return Fail("UIAUnavailable");
    }

    private static BridgeResponse Fail(string code) => new() { Ok = false, Error = code };
}

/// <summary>
/// An element read through UI Automation. Everything the walk looks at (name,
/// type, place, password, offscreen, enabled) comes back in the one call that
/// fetched the element (a CacheRequest), so a tree of thousands of nodes
/// (Electron, Office) costs one round trip per parent, not one per property.
/// </summary>
[SupportedOSPlatform("windows")]
internal sealed class UiaNode : IUiNode
{
    private readonly AutomationElement _element;
    private readonly CacheRequest _cache;

    public UiaNode(AutomationElement element, CacheRequest cache)
    {
        _element = element;
        _cache = cache;
    }

    public static CacheRequest NewCache()
    {
        var cache = new CacheRequest { AutomationElementMode = AutomationElementMode.Full, TreeScope = TreeScope.Element };
        foreach (var p in new[]
        {
            AutomationElement.NameProperty, AutomationElement.ControlTypeProperty,
            AutomationElement.BoundingRectangleProperty, AutomationElement.IsPasswordProperty,
            AutomationElement.IsOffscreenProperty, AutomationElement.IsEnabledProperty,
        })
            cache.Add(p);
        return cache;
    }

    public string Role => _element.Cached.ControlType.ProgrammaticName.Replace("ControlType.", "");
    public string Name => _element.Cached.Name ?? "";
    public bool IsPassword => _element.Cached.IsPassword;
    public bool IsOffscreen => _element.Cached.IsOffscreen;
    public bool IsEnabled => _element.Cached.IsEnabled;
    public UiRect Bounds => ToRect(_element.Cached.BoundingRectangle);

    public IUiNode? Parent
    {
        get
        {
            // Null at the desktop's own element, the top of every chain.
            var parent = TreeWalker.ControlViewWalker.GetParent(_element, _cache);
            return parent is null ? null : new UiaNode(parent, _cache);
        }
    }

    public IEnumerable<IUiNode> Children()
    {
        // One child per call (first, then next sibling), each with its
        // properties cached, so the caller can stop after any of them.
        AutomationElement? child;
        try
        {
            child = TreeWalker.ControlViewWalker.GetFirstChild(_element, _cache);
        }
        catch (ElementNotAvailableException)
        {
            ChildrenCut = true;
            yield break;
        }
        while (child is not null)
        {
            yield return new UiaNode(child, _cache);
            try
            {
                child = TreeWalker.ControlViewWalker.GetNextSibling(child, _cache);
            }
            catch (ElementNotAvailableException)
            {
                ChildrenCut = true;
                yield break;
            }
        }
    }

    public bool ChildrenCut { get; private set; }

    public bool Same(IUiNode other) => other is UiaNode o && Automation.Compare(_element, o._element);

    // The place and visibility now, not as they were when the element was read.
    public UiRect LiveBounds() => ToRect(_element.Current.BoundingRectangle);
    public bool LiveOffscreen() => _element.Current.IsOffscreen;

    private static UiRect ToRect(Rect r)
    {
        if (r.IsEmpty || double.IsInfinity(r.Width) || double.IsInfinity(r.Height))
            return default;
        var left = (int)Math.Floor(r.Left);
        var top = (int)Math.Floor(r.Top);
        return new UiRect(left, top, (int)Math.Ceiling(r.Right) - left, (int)Math.Ceiling(r.Bottom) - top);
    }
}
