using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class RingLayoutTests
{
    private static MonitorWork Screen(int x, int y, int w, int h, uint dpi, int taskbar = 0) =>
        new(new MonitorArea(new PhysicalRect(x, y, w, h), dpi), new PhysicalRect(x, y, w, h - taskbar));

    private static readonly MonitorWork P100 = Screen(0, 0, 1920, 1080, 96, taskbar: 40);
    private static readonly MonitorWork P125 = Screen(0, 0, 2400, 1350, 120, taskbar: 50);
    private static readonly MonitorWork P150 = Screen(0, 0, 2880, 1620, 144, taskbar: 60);

    [Theory]
    [InlineData(96)]
    [InlineData(120)]
    [InlineData(144)]
    public void TheRingStandsOffTheControlByTheSameDipsAtEveryScaling(uint dpi)
    {
        var mon = Screen(0, 0, 3000, 2000, dpi);
        var s = dpi / 96.0;
        var control = new PhysicalRect((int)(400 * s), (int)(300 * s), (int)(100 * s), (int)(40 * s));
        var plan = RingLayout.Plan(control, [mon])!;
        // The ring is the control grown by Inflate DIPs on every side, measured from the window's corner.
        Assert.Equal(100 + 2 * RingLayout.Inflate, plan.Ring.Width, 2.0);
        Assert.Equal(40 + 2 * RingLayout.Inflate, plan.Ring.Height, 2.0);
        // And the window really is where the control's ring is: window origin plus the ring's offset is the control minus the inflate.
        var ringLeftPx = plan.Window.X + plan.Ring.X * s;
        Assert.Equal(control.X - RingLayout.Inflate * s, ringLeftPx, 1.0);
        var ringTopPx = plan.Window.Y + plan.Ring.Y * s;
        Assert.Equal(control.Y - RingLayout.Inflate * s, ringTopPx, 1.0);
        Assert.Equal(mon.Monitor, plan.Monitor);
        Assert.Null(plan.Label);
    }

    [Fact]
    public void TheWindowHoldsTheWholeRingAndItsLine()
    {
        var plan = RingLayout.Plan(new PhysicalRect(500, 400, 120, 40), [P100])!;
        Assert.True(plan.Ring.X >= RingLayout.Stroke - 0.01);
        Assert.True(plan.Ring.Y >= RingLayout.Stroke - 0.01);
        Assert.True(plan.Ring.X + plan.Ring.Width + RingLayout.Stroke <= plan.Window.Width + 0.01);
        Assert.True(plan.Ring.Y + plan.Ring.Height + RingLayout.Stroke <= plan.Window.Height + 0.01);
    }

    [Fact]
    public void TheLabelIsAboveTheControlWhenThereIsRoom()
    {
        var plan = RingLayout.Plan(new PhysicalRect(500, 400, 120, 40), [P100], 220, 44)!;
        Assert.False(plan.LabelBelow);
        Assert.True(plan.Label!.Value.Y + plan.Label.Value.Height <= plan.Ring.Y, "the label sits above the ring");
        Assert.Equal(plan.Ring.X, plan.Label.Value.X, 0.6);
    }

    [Fact]
    public void AtTheTopEdgeTheLabelFlipsBelow()
    {
        var plan = RingLayout.Plan(new PhysicalRect(500, 8, 120, 40), [P100], 220, 44)!;
        Assert.True(plan.LabelBelow);
        Assert.True(plan.Label!.Value.Y >= plan.Ring.Y + plan.Ring.Height, "the label sits below the ring");
    }

    [Fact]
    public void ALabelThatFitsNeitherWayStaysInsideTheWorkArea()
    {
        // A control as tall as the screen's work area: no room above or below.
        var plan = RingLayout.Plan(new PhysicalRect(300, 0, 400, 1040), [P100], 220, 44)!;
        Assert.False(plan.LabelBelow);
        var label = plan.Label!.Value;
        var topPx = plan.Window.Y + label.Y;
        var bottomPx = topPx + label.Height;
        Assert.True(topPx >= P100.Work.Y - 1 && bottomPx <= P100.Work.Bottom + 1);
    }

    [Fact]
    public void TheLabelIsKeptOffTheTaskbar()
    {
        // A control at the bottom edge: above is fine, and the label never ends under the taskbar.
        var plan = RingLayout.Plan(new PhysicalRect(500, 1000, 120, 30), [P100], 220, 44)!;
        var label = plan.Label!.Value;
        Assert.True(plan.Window.Y + label.Y + label.Height <= P100.Work.Bottom + 1);
    }

    [Fact]
    public void ALabelAtTheRightEdgeIsPulledBackOntoTheScreen()
    {
        var plan = RingLayout.Plan(new PhysicalRect(1850, 500, 60, 30), [P100], 300, 44)!;
        var label = plan.Label!.Value;
        var rightPx = plan.Window.X + label.X + label.Width;
        Assert.True(rightPx <= 1920 + 1, $"right edge {rightPx}");
        Assert.True(plan.Window.X + label.X >= 0);
    }

    [Fact]
    public void LabelSizesAreDipsSoTheyScaleWithTheMonitor()
    {
        var plan = RingLayout.Plan(new PhysicalRect(600, 500, 90, 45), [P150], 200, 40)!;
        Assert.Equal(200, plan.Label!.Value.Width, 1.0);
        Assert.Equal(40, plan.Label.Value.Height, 1.0);
    }

    [Fact]
    public void OnAMonitorLeftOfThePrimaryTheRingStillLandsOnTheControl()
    {
        var left = Screen(-2400, -200, 2400, 1350, 120, taskbar: 50);
        var control = new PhysicalRect(-1900, 100, 150, 50);
        var plan = RingLayout.Plan(control, [left, P100], 220, 44)!;
        Assert.Equal(left.Monitor, plan.Monitor);
        Assert.True(plan.Window.X < 0);
        var s = 1.25;
        Assert.Equal(control.X - RingLayout.Inflate * s, plan.Window.X + plan.Ring.X * s, 1.0);
        Assert.Equal(control.Y - RingLayout.Inflate * s, plan.Window.Y + plan.Ring.Y * s, 1.0);
        Assert.True(left.Monitor.Bounds.Intersect(plan.Window) == plan.Window, "the window is on that monitor");
    }

    [Fact]
    public void OnAMonitorAboveThePrimaryTheLabelFlipsAtThatMonitorsTop()
    {
        var above = Screen(0, -1080, 1920, 1080, 96, taskbar: 0);
        var plan = RingLayout.Plan(new PhysicalRect(400, -1075, 100, 30), [above, P100], 200, 40)!;
        Assert.True(plan.LabelBelow);
        Assert.True(plan.Window.Y >= -1080);
    }

    [Fact]
    public void TheMonitorThatHoldsMostOfTheControlIsTheOne()
    {
        var right = Screen(1920, 0, 1920, 1080, 96);
        // 90 px on the primary, 30 on the second.
        var plan = RingLayout.Plan(new PhysicalRect(1830, 400, 120, 40), [P100, right])!;
        Assert.Equal(P100.Monitor, plan.Monitor);
        Assert.True(plan.Window.Right <= 1920, "cut to the monitor it is on");
    }

    [Fact]
    public void NoMonitorOrNothingToRingIsNoPlan()
    {
        Assert.Null(RingLayout.Plan(new PhysicalRect(0, 0, 10, 10), []));
        Assert.Null(RingLayout.Plan(new PhysicalRect(10, 10, 0, 10), [P100]));
    }

    [Fact]
    public void ACardGoesBelowTheControlWithItsLeftEdges()
    {
        var card = RingLayout.Card(new PhysicalRect(300, 200, 120, 30), 500, 200, [P100])!.Value;
        Assert.Equal(300, card.X);
        Assert.Equal(200 + 30 + 10, card.Y);
        Assert.Equal(new PhysicalRect(300, 240, 500, 200), card);
    }

    [Fact]
    public void ACardGoesAboveWhenThereIsNoRoomBelow()
    {
        var card = RingLayout.Card(new PhysicalRect(300, 900, 120, 30), 500, 200, [P100])!.Value;
        Assert.Equal(900 - 10 - 200, card.Y);
    }

    [Fact]
    public void ACardIsKeptInsideTheWorkArea()
    {
        var card = RingLayout.Card(new PhysicalRect(1800, 100, 100, 30), 500, 200, [P100])!.Value;
        Assert.Equal(1920 - 500, card.X);
        var tall = RingLayout.Card(new PhysicalRect(300, 500, 100, 30), 500, 1000, [P100])!.Value;
        Assert.True(tall.Y >= 0 && tall.Bottom <= P100.Work.Bottom);
    }

    [Fact]
    public void TheCardGapIsTheSameDipsAtEveryScaling()
    {
        Assert.Equal(13, RingLayout.Card(new PhysicalRect(300, 200, 100, 30), 500, 200, [P125])!.Value.Y - 230);
        Assert.Equal(15, RingLayout.Card(new PhysicalRect(300, 200, 100, 30), 500, 200, [P150])!.Value.Y - 230);
    }

    [Fact]
    public void ACardOnASecondMonitorStaysOnIt()
    {
        var right = Screen(1920, 0, 2400, 1350, 120, taskbar: 50);
        var card = RingLayout.Card(new PhysicalRect(2000, 1300, 100, 30), 600, 300, [P100, right])!.Value;
        Assert.True(card.X >= 1920 && card.Right <= 1920 + 2400);
        Assert.True(card.Bottom <= right.Work.Bottom);
    }

    [Fact]
    public void NoMonitorIsNoCardPlace() => Assert.Null(RingLayout.Card(new PhysicalRect(0, 0, 10, 10), 10, 10, []));
}
