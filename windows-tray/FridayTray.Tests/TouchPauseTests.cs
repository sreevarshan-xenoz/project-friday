using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class TouchPauseTests
{
    private static TouchPause Armed(long at = 0)
    {
        var t = new TouchPause();
        t.Update(switchOn: true, driving: true, at);
        return t;
    }

    private const long Later = TouchPause.SettleMs + 1;

    [Fact]
    public void NothingIsWatchedWhileNothingDrivesOrTheSwitchIsOff()
    {
        var t = new TouchPause();
        Assert.False(t.WantsHook);
        t.Update(switchOn: true, driving: false, 0);
        Assert.False(t.WantsHook);
        t.Update(switchOn: false, driving: true, 0);
        Assert.False(t.WantsHook);
        Assert.False(t.Touch(TouchKind.Press, injected: false, 0, 0, 5000));
    }

    [Fact]
    public void TheHookIsWantedExactlyWhileItDrivesAndNobodyHasTouched()
    {
        var t = Armed();
        Assert.True(t.WantsHook);
        Assert.True(t.Touch(TouchKind.Press, injected: false, 0, 0, Later));
        Assert.False(t.WantsHook, "the hook comes out as soon as the pause is decided");
        t.Update(true, true, Later + 10);
        Assert.False(t.WantsHook, "still driving: it stays paused, the hook stays out");
        t.Update(true, false, Later + 20);
        t.Update(true, true, Later + 30);
        Assert.True(t.WantsHook, "a new task is watched again");
    }

    [Fact]
    public void FridaysOwnInputIsNeverATouch()
    {
        var t = Armed();
        Assert.False(t.Touch(TouchKind.Press, injected: true, 10, 10, Later));
        Assert.False(t.Touch(TouchKind.Move, injected: true, 500, 500, Later));
        Assert.True(t.WantsHook);
        Assert.Equal(TouchPause.Phase.Watching, t.State);
    }

    [Fact]
    public void ARealPressPausesOnceAndOnlyOnce()
    {
        var t = Armed();
        Assert.True(t.Touch(TouchKind.Press, injected: false, 0, 0, Later));
        Assert.False(t.Touch(TouchKind.Press, injected: false, 0, 0, Later + 5), "said once");
        Assert.Equal(TouchPause.Phase.Paused, t.State);
    }

    [Fact]
    public void InputRightAfterTheHookWentInIsTheAsksOwnKeyAndIsIgnored()
    {
        var t = Armed(at: 1000);
        Assert.False(t.Touch(TouchKind.Press, injected: false, 0, 0, 1000 + TouchPause.SettleMs - 1));
        Assert.True(t.Touch(TouchKind.Press, injected: false, 0, 0, 1000 + TouchPause.SettleMs));
    }

    [Fact]
    public void AMouseThatJittersIsNotATouchButOneThatTravelsIs()
    {
        var t = Armed();
        Assert.False(t.Touch(TouchKind.Move, false, 400, 300, Later), "the first position is only where it was");
        Assert.False(t.Touch(TouchKind.Move, false, 403, 298, Later + 1));
        Assert.False(t.Touch(TouchKind.Move, false, 400 + TouchPause.MoveSlop, 300, Later + 2), "exactly the slop is still jitter");
        Assert.True(t.Touch(TouchKind.Move, false, 400 + TouchPause.MoveSlop + 1, 300, Later + 3));
    }

    [Fact]
    public void TheMarkerEndingOrTheSwitchGoingOffDisarms()
    {
        var t = Armed();
        t.Update(true, false, 10);
        Assert.False(t.WantsHook);
        Assert.False(t.Touch(TouchKind.Press, false, 0, 0, Later));
        t = Armed();
        t.Update(false, true, 10);
        Assert.False(t.WantsHook);
    }

    [Fact]
    public void AMarkerLeftByADeadDaemonIsNotDriving()
    {
        var now = new DateTime(2026, 12, 15, 12, 0, 0, DateTimeKind.Utc);
        Assert.False(TouchPause.Driving(null, now));
        Assert.True(TouchPause.Driving(now.AddMinutes(-1), now));
        Assert.False(TouchPause.Driving(now - TouchPause.MarkerMaxAge, now));
    }

    [Fact]
    public void OffUntilItsFlagFileExistsAndOffWhenListedOff()
    {
        var none = new Dictionary<string, string>();
        Assert.False(TouchPause.IsOn(none, flagExists: false));
        Assert.True(TouchPause.IsOn(none, flagExists: true));
        Assert.False(TouchPause.IsOn(new Dictionary<string, string> { [AppSettings.FeaturesOff] = "pause-on-touch" }, flagExists: true));
    }

    [Fact]
    public void TheFilesAreWhereTheDaemonAndTheSettingsPutThem()
    {
        var p = new Paths(@"C:\state", @"C:\config");
        Assert.Equal(Path.Combine(p.StateDir, "driving"), TouchPause.MarkerFile(p));
        Assert.Equal(Path.Combine(p.ConfigDir, "pause-on-touch"), TouchPause.FlagFile(p));
        Assert.Contains(AppSettings.Features, f => f.Name == TouchPause.SwitchName);
    }
}
