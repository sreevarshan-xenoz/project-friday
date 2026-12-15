using Xunit;
using FridayTray.Core;

namespace FridayTray.Tests;

public class DpiRectTests
{
    private static readonly MonitorArea Primary100 = new(new PhysicalRect(0, 0, 1920, 1080), 96);
    private static readonly MonitorArea Primary125 = new(new PhysicalRect(0, 0, 2400, 1350), 120);
    private static readonly MonitorArea Primary150 = new(new PhysicalRect(0, 0, 2880, 1620), 144);

    [Theory]
    [InlineData(96, 1.0)]
    [InlineData(120, 1.25)]
    [InlineData(144, 1.5)]
    public void ScaleIsTheDpiOver96(uint dpi, double scale) =>
        Assert.Equal(scale, new MonitorArea(new PhysicalRect(0, 0, 10, 10), dpi).Scale);

    [Fact]
    public void AtOneHundredPercentDipsArePixels()
    {
        var d = DpiRect.ToDips(new PhysicalRect(160, 80, 30, 24), Primary100);
        Assert.Equal(new DpiRect(160, 80, 30, 24), d);
    }

    [Fact]
    public void AtOneTwentyFiveAndOneFiftyPercentTheSamePhysicalPlaceIsFewerDips()
    {
        var control = new PhysicalRect(300, 150, 120, 60);
        Assert.Equal(new DpiRect(240, 120, 96, 48), DpiRect.ToDips(control, Primary125));
        Assert.Equal(new DpiRect(200, 100, 80, 40), DpiRect.ToDips(control, Primary150));
    }

    [Theory]
    [InlineData(96)]
    [InlineData(120)]
    [InlineData(144)]
    public void ADipRectComesBackToTheSamePhysicalPlace(uint dpi)
    {
        var monitor = new MonitorArea(new PhysicalRect(0, 0, 3000, 2000), dpi);
        foreach (var r in new[]
        {
            new PhysicalRect(0, 0, 1, 1), new PhysicalRect(301, 149, 117, 63), new PhysicalRect(2999, 1999, 1, 1),
        })
            Assert.Equal(r, DpiRect.ToDips(r, monitor).ToPhysical(monitor));
    }

    [Fact]
    public void ASecondMonitorLeftOfThePrimaryHasNegativePlacesAndItsOwnScaling()
    {
        // 4K at 150% on the left (physical x -3840..-1), 1080p at 100% primary.
        var left = new MonitorArea(new PhysicalRect(-3840, 0, 3840, 2160), 144);
        var monitors = new[] { Primary100, left };
        var control = new PhysicalRect(-1920, 300, 150, 60);
        Assert.Equal(left, DpiRect.MonitorFor(control, monitors));
        var d = DpiRect.ToDips(control, left);
        Assert.Equal(new DpiRect(1280, 200, 100, 40), d);
        Assert.Equal(control, d.ToPhysical(left));
    }

    [Fact]
    public void AControlOnTheEdgeBelongsToTheMonitorWithMostOfIt()
    {
        var right = new MonitorArea(new PhysicalRect(1920, 0, 2560, 1440), 120);
        var monitors = new[] { Primary100, right };
        Assert.Equal(Primary100, DpiRect.MonitorFor(new PhysicalRect(1800, 100, 150, 50), monitors));
        Assert.Equal(right, DpiRect.MonitorFor(new PhysicalRect(1890, 100, 150, 50), monitors));
    }

    [Fact]
    public void APlaceOffEveryMonitorGoesToTheNearestOne()
    {
        var right = new MonitorArea(new PhysicalRect(1920, 0, 1920, 1080), 96);
        var monitors = new[] { Primary100, right };
        Assert.Equal(right, DpiRect.MonitorFor(new PhysicalRect(4000, 10, 20, 20), monitors));
        Assert.Null(DpiRect.MonitorFor(new PhysicalRect(0, 0, 5, 5), []));
    }

    [Fact]
    public void ARingIsInflatedInDips() =>
        Assert.Equal(new DpiRect(96, 46, 38, 32), new DpiRect(100, 50, 30, 24).Inflate(4));
}
