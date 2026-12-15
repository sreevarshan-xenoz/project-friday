namespace FridayTray.Core;

/// <summary>A monitor and the part of it that programs may use (not under the taskbar), both in physical pixels.</summary>
public readonly record struct MonitorWork(MonitorArea Monitor, PhysicalRect Work);

/// <summary>
/// Where the ring window goes and what is drawn in it. <see cref="Window"/> is physical (put there with
/// SetWindowPos, so it lands on the right monitor at any scaling); <see cref="Ring"/> and <see cref="Label"/>
/// are DIPs from the window's own top-left corner, at the scale of <see cref="Monitor"/>.
/// </summary>
public sealed record RingPlan(PhysicalRect Window, MonitorArea Monitor, DpiRect Ring, DpiRect? Label, bool LabelBelow);

/// <summary>The geometry of the ring overlay and of the answer card beside a picked control. Pure; the tray reads the monitors.</summary>
public static class RingLayout
{
    /// <summary>How far outside the control the ring stands, the ring's line, and the room between the ring and its label, in DIPs.</summary>
    public const double Inflate = 5, Stroke = 3, Gap = 6;

    /// <summary>How far an anchored answer card stands from the control, in DIPs.</summary>
    public const double CardGap = 10;

    private static MonitorWork? Pick(PhysicalRect target, IReadOnlyList<MonitorWork> monitors)
    {
        var area = DpiRect.MonitorFor(target, monitors.Select(m => m.Monitor).ToList());
        if (area is null)
            return null;
        foreach (var m in monitors)
            if (m.Monitor == area)
                return m;
        return null;
    }

    /// <summary>
    /// The ring round <paramref name="target"/> on the monitor that holds it, and (with a label of
    /// <paramref name="labelWidth"/> x <paramref name="labelHeight"/> DIPs, 0 for none) the label above
    /// it, below it when there is no room above, kept inside the monitor's work area. Null when there is
    /// no monitor or nothing of the ring is on it.
    /// </summary>
    public static RingPlan? Plan(PhysicalRect target, IReadOnlyList<MonitorWork> monitors, double labelWidth = 0, double labelHeight = 0)
    {
        if (Pick(target, monitors) is not { } m || target.Width <= 0 || target.Height <= 0)
            return null;
        var s = m.Monitor.Scale;
        var work = m.Work;
        double ringL = target.X - Inflate * s, ringT = target.Y - Inflate * s;
        double ringR = target.Right + Inflate * s, ringB = target.Bottom + Inflate * s;

        double lw = Math.Ceiling(labelWidth * s), lh = Math.Ceiling(labelHeight * s), gap = Gap * s;
        double labelX = 0, labelY = 0;
        var below = false;
        var hasLabel = labelWidth > 0 && labelHeight > 0;
        if (hasLabel)
        {
            labelX = lw >= work.Width ? work.X : Math.Clamp(ringL, work.X, work.Right - lw);
            labelY = ringT - gap - lh;
            if (labelY < work.Y)
            {
                below = ringB + gap + lh <= work.Bottom;
                // Room neither above nor below: inside the ring, along its top edge.
                labelY = below ? ringB + gap : ringT + gap;
            }
            labelY = Math.Clamp(labelY, work.Y, Math.Max(work.Y, work.Bottom - lh));
        }

        // The window holds the ring (with its line) and the label, cut to the monitor.
        var margin = Math.Ceiling(Stroke * s);
        double l = ringL - margin, t = ringT - margin, r = ringR + margin, b = ringB + margin;
        if (hasLabel)
        {
            l = Math.Min(l, labelX);
            t = Math.Min(t, labelY);
            r = Math.Max(r, labelX + lw);
            b = Math.Max(b, labelY + lh);
        }
        var window = Px(l, t, r, b).Intersect(m.Monitor.Bounds);
        if (window.Width <= 0 || window.Height <= 0)
            return null;

        // From the window's own corner, at the monitor's scale.
        var here = new MonitorArea(window, m.Monitor.Dpi);
        static PhysicalRect Px(double x1, double y1, double x2, double y2) =>
            new((int)Math.Floor(x1), (int)Math.Floor(y1), (int)Math.Ceiling(x2) - (int)Math.Floor(x1), (int)Math.Ceiling(y2) - (int)Math.Floor(y1));
        return new RingPlan(window, m.Monitor,
            DpiRect.ToDips(Px(ringL, ringT, ringR, ringB), here),
            hasLabel ? DpiRect.ToDips(Px(labelX, labelY, labelX + lw, labelY + lh), here) : null,
            below);
    }

    /// <summary>
    /// Where the answer card goes beside a picked control: its left edge on the control's, below it, above it
    /// when there is no room below, always inside the work area of the monitor that holds the control. A card
    /// that fits neither above nor below sits as close below as the work area allows. Physical pixels, the
    /// card's own size (not its shadow margin). Null when no monitor holds the control.
    /// </summary>
    public static PhysicalRect? Card(PhysicalRect anchor, int cardWidth, int cardHeight, IReadOnlyList<MonitorWork> monitors)
    {
        if (Pick(anchor, monitors) is not { } m)
            return null;
        var work = m.Work;
        var gap = (int)Math.Round(CardGap * m.Monitor.Scale, MidpointRounding.AwayFromZero);
        var x = cardWidth >= work.Width ? work.X : Math.Clamp(anchor.X, work.X, work.Right - cardWidth);
        var y = anchor.Bottom + gap;
        if (y + cardHeight > work.Bottom)
        {
            var above = anchor.Y - gap - cardHeight;
            y = above >= work.Y ? above : y;
        }
        y = Math.Clamp(y, work.Y, Math.Max(work.Y, work.Bottom - cardHeight));
        return new PhysicalRect(x, y, cardWidth, cardHeight);
    }
}
