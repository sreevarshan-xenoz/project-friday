namespace FridayTray.Core;

/// <summary>A place in physical desktop pixels, as the host's UI Automation reads and the daemon's <c>anchor</c> give it.</summary>
public readonly record struct PhysicalRect(int X, int Y, int Width, int Height)
{
    public int Right => X + Width;
    public int Bottom => Y + Height;

    public PhysicalRect Intersect(PhysicalRect o)
    {
        var x1 = Math.Max(X, o.X);
        var y1 = Math.Max(Y, o.Y);
        var x2 = Math.Min(Right, o.Right);
        var y2 = Math.Min(Bottom, o.Bottom);
        return x2 <= x1 || y2 <= y1 ? default : new PhysicalRect(x1, y1, x2 - x1, y2 - y1);
    }
}

/// <summary>One monitor: where it is on the desktop in physical pixels, and its DPI (96 = 100%, 120 = 125%, 144 = 150%).</summary>
public readonly record struct MonitorArea(PhysicalRect Bounds, uint Dpi)
{
    public double Scale => Dpi / 96.0;
}

/// <summary>
/// A place in device-independent pixels (WPF's unit) on one monitor, measured
/// from that monitor's top-left corner. The ring and the anchored answer are
/// drawn from these in a Per-Monitor v2 process: the window is put at the
/// physical place with SetWindowPos (so it lands on the right monitor at any
/// scaling, including negative places on a monitor left of or above the
/// primary), and what is drawn inside it is sized in these.
/// </summary>
public readonly record struct DpiRect(double X, double Y, double Width, double Height)
{
    /// <summary>The monitor that holds most of <paramref name="rect"/>; the nearest one to its centre when none does.</summary>
    public static MonitorArea? MonitorFor(PhysicalRect rect, IReadOnlyList<MonitorArea> monitors)
    {
        MonitorArea? best = null;
        long bestArea = 0;
        foreach (var m in monitors)
        {
            var o = rect.Intersect(m.Bounds);
            var area = (long)o.Width * o.Height;
            if (area > bestArea)
            {
                best = m;
                bestArea = area;
            }
        }
        if (best is not null || monitors.Count == 0)
            return best;
        double cx = rect.X + rect.Width / 2.0, cy = rect.Y + rect.Height / 2.0;
        return monitors.MinBy(m =>
        {
            var dx = Math.Max(0, Math.Max(m.Bounds.X - cx, cx - m.Bounds.Right));
            var dy = Math.Max(0, Math.Max(m.Bounds.Y - cy, cy - m.Bounds.Bottom));
            return dx * dx + dy * dy;
        });
    }

    /// <summary>A physical place as DIPs on <paramref name="monitor"/>, from its top-left corner.</summary>
    public static DpiRect ToDips(PhysicalRect rect, MonitorArea monitor)
    {
        var s = monitor.Scale;
        return new DpiRect(
            (rect.X - monitor.Bounds.X) / s, (rect.Y - monitor.Bounds.Y) / s,
            rect.Width / s, rect.Height / s);
    }

    /// <summary>The physical place a DIP rect on <paramref name="monitor"/> is (to the nearest pixel).</summary>
    public PhysicalRect ToPhysical(MonitorArea monitor)
    {
        var s = monitor.Scale;
        var x = monitor.Bounds.X + (int)Math.Round(X * s);
        var y = monitor.Bounds.Y + (int)Math.Round(Y * s);
        return new PhysicalRect(
            x, y,
            monitor.Bounds.X + (int)Math.Round((X + Width) * s) - x,
            monitor.Bounds.Y + (int)Math.Round((Y + Height) * s) - y);
    }

    /// <summary>A margin of <paramref name="dips"/> all round (a ring drawn outside the control).</summary>
    public DpiRect Inflate(double dips) => new(X - dips, Y - dips, Width + 2 * dips, Height + 2 * dips);
}
