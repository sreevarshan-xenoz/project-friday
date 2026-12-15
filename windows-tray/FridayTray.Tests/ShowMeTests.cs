using FridayTray.Core;
using Xunit;

namespace FridayTray.Tests;

public class ShowMeTests
{
    [Theory]
    [InlineData("where's output devices?")]
    [InlineData("Where is the save button")]
    [InlineData("where are the sound settings")]
    [InlineData("where do I find dark mode")]
    [InlineData("where can I find the print option")]
    [InlineData("show me the save button")]
    [InlineData("  Show me where the volume is ")]
    [InlineData("where’s the menu")]
    public void TheLinuxAskBoxWordsAskForARing(string question) =>
        Assert.Equal(question.Trim(), ShowMe.Query(question));

    [Theory]
    [InlineData("")]
    [InlineData("   ")]
    [InlineData("where")]
    [InlineData("where is")]
    [InlineData("show me")]
    [InlineData("whereas the sky is blue")]
    [InlineData("what is the capital of France")]
    [InlineData("tell me where the save button is")]
    [InlineData("show")]
    public void OtherQuestionsAreAskedAsUsual(string question) =>
        Assert.Null(ShowMe.Query(question));

    [Fact]
    public void ANullQuestionIsNoRing() => Assert.Null(ShowMe.Query(null));

    [Fact]
    public void AVeryLongQuestionIsCutLikeTheDaemonsOwn() =>
        Assert.Equal(200, ShowMe.Query("show me " + new string('x', 500))!.Length);

    [Fact]
    public void AFoundControlGivesItsPlaceAndWhy()
    {
        var r = ShowMe.ParseWhere("{\"found\":true,\"id\":\"c3\",\"name\":\"Save\",\"reason\":\"In the toolbar, next to Open\",\"bounds\":{\"x\":-1900,\"y\":40,\"width\":96,\"height\":32}}\n");
        Assert.True(r.Found);
        Assert.Equal("Save", r.Name);
        Assert.Equal("In the toolbar, next to Open", r.Reason);
        Assert.Equal(new PhysicalRect(-1900, 40, 96, 32), r.Bounds);
    }

    [Fact]
    public void AMissGivesTheDaemonsPlainReason()
    {
        var r = ShowMe.ParseWhere("{\"found\":false,\"reason\":\"This window looks private, so FRIDAY didn't read it and nothing was sent.\"}");
        Assert.False(r.Found);
        Assert.Null(r.Bounds);
        Assert.Equal("This window looks private, so FRIDAY didn't read it and nothing was sent.", r.Reason);
    }

    [Fact]
    public void AMissWithNoReasonStillSaysSomething() =>
        Assert.Equal("FRIDAY couldn't find that.", ShowMe.ParseWhere("{\"found\":false}").Reason);

    [Theory]
    [InlineData("")]
    [InlineData("cannot reach daemon: could not start friday-ctl (no such file)")]
    [InlineData("{\"error\":\"x\"}")]
    public void NoAnswerAtAllIsSaidInWords(string output)
    {
        var r = ShowMe.ParseWhere(output);
        Assert.False(r.Found);
        Assert.Equal(ShowMe.NoAnswer, r.Reason);
    }

    [Theory]
    [InlineData("{\"found\":true,\"name\":\"Save\",\"reason\":\"\"}")]
    [InlineData("{\"found\":true,\"name\":\"Save\",\"bounds\":{\"x\":1,\"y\":2,\"width\":0,\"height\":5}}")]
    public void AFindWithNoPlaceDrawsNothing(string output)
    {
        var r = ShowMe.ParseWhere(output);
        Assert.False(r.Found);
        Assert.Equal(ShowMe.NotWhere, r.Reason);
    }

    [Theory]
    [InlineData("Couldn't find \"dark mode\" in notepad.", true)]
    [InlineData("FRIDAY can't see controls inside Game (its accessibility tree isn't available).", true)]
    [InlineData("This window looks private, so FRIDAY didn't read it and nothing was sent.", false)]
    [InlineData("FRIDAY is stopped by the panic switch (friday panic off to turn it back on).", false)]
    [InlineData("Private mode is on and no local model is set up, so nothing left this computer.", false)]
    [InlineData("That window moved or closed before FRIDAY could point at it.", false)]
    [InlineData("Show me where is turned off (friday feature show-me on).", false)]
    public void OnlyAMissThatIsNoRefusalGoesOnAsAnOrdinaryQuestion(string reason, bool goesOn) =>
        Assert.Equal(goesOn, ShowMe.FallsThrough(reason));

    [Fact]
    public void APointAsksReceiptLineCarriesTheControlsPlace()
    {
        var line = "{\"receipt\":\"notepad · the control you pointed at\",\"anchor\":{\"x\":120,\"y\":-30,\"width\":80,\"height\":24}}";
        Assert.Equal(new PhysicalRect(120, -30, 80, 24), ShowMe.AnchorLine(line));
        Assert.Equal("notepad · the control you pointed at", Asking.ReceiptLine(line));
    }

    [Theory]
    [InlineData("{\"receipt\":\"x\"}")]
    [InlineData("{\"receipt\":\"x\",\"anchor\":{\"x\":1,\"y\":2,\"width\":0,\"height\":4}}")]
    [InlineData("{\"receipt\":\"x\",\"anchor\":{\"x\":\"1\",\"y\":2,\"width\":3,\"height\":4}}")]
    [InlineData("{\"receipt\":\"x\",\"anchor\":null}")]
    [InlineData("{\"partial\":\"hi\"}")]
    [InlineData("{\"receipt\":")]
    public void NoPlaceOrAnEmptyOneIsNoAnchor(string line) => Assert.Null(ShowMe.AnchorLine(line));

    [Fact]
    public void TheFinishedResultsAnchorIsFoundToo()
    {
        var output = "{\"partial\":\"a\"}\n{\"receipt\":\"x\"}\n{\"response\":\"Done\",\"anchor\":{\"x\":5,\"y\":6,\"width\":7,\"height\":8}}\n";
        Assert.Equal(new PhysicalRect(5, 6, 7, 8), ShowMe.AnchorIn(output));
        Assert.Null(ShowMe.AnchorIn("{\"response\":\"Done\"}"));
    }

    [Fact]
    public void TheLabelNamesTheControlAndSaysWhy()
    {
        var (title, reason) = ShowMe.Label("Save", "In the top toolbar, next to Open");
        Assert.Equal("Here: Save", title);
        Assert.Equal("In the top toolbar, next to Open", reason);
    }

    [Fact]
    public void WithoutAReasonThereIsNoSecondLine()
    {
        Assert.Null(ShowMe.Label("Save", "").Reason);
        Assert.Null(ShowMe.Label("Save", "   ").Reason);
        Assert.Null(ShowMe.Label("Save", null).Reason);
    }

    [Fact]
    public void WithoutANameItIsJustHere() => Assert.Equal("Here", ShowMe.Label("  ", "x").Title);

    [Fact]
    public void ALongNameAndReasonAreCutWithAnEllipsis()
    {
        var (title, reason) = ShowMe.Label(new string('n', 100), new string('r', 300));
        Assert.Equal("Here: ".Length + ShowMe.MaxName, title.Length);
        Assert.EndsWith("…", title);
        Assert.Equal(ShowMe.MaxReason, reason!.Length);
        Assert.EndsWith("…", reason);
    }

    [Fact]
    public void LinesAndRunsOfSpacesInALabelBecomeOneSpace() =>
        Assert.Equal("Here: Open file", ShowMe.Label("Open\r\n  file", null).Title);

    [Theory]
    [InlineData(true, false, false, true)]
    [InlineData(false, false, false, false)]
    [InlineData(true, true, false, false)]
    [InlineData(true, false, true, false)]
    public void ARingIsDrawnOnlyWithTheSwitchOnAndNoPrivateModeOrPanic(bool on, bool priv, bool panic, bool shown) =>
        Assert.Equal(shown, ShowMe.CanShow(on, priv, panic));

    private static RingWatch Watch(bool on = true, bool priv = false, bool panic = false, long fg = 7, long was = 7, bool ours = false) =>
        new(on, priv, panic, fg, was, ours);

    [Fact]
    public void NothingHidesARingThatIsLeftAlone() => Assert.Null(ShowMe.Due(Watch()));

    [Fact]
    public void PanicHidesItBeforeAnythingElse() =>
        Assert.Equal(RingEvent.Panic, ShowMe.Due(Watch(panic: true, priv: true, on: false, fg: 9)));

    [Fact]
    public void PrivateModeHidesIt() => Assert.Equal(RingEvent.PrivateMode, ShowMe.Due(Watch(priv: true)));

    [Fact]
    public void TurningTheSwitchOffHidesIt() => Assert.Equal(RingEvent.SwitchOff, ShowMe.Due(Watch(on: false)));

    [Fact]
    public void AnotherProgramsWindowTakingTheFrontHidesIt() =>
        Assert.Equal(RingEvent.ForegroundChanged, ShowMe.Due(Watch(fg: 9, was: 7)));

    [Fact]
    public void FridaysOwnWindowTakingTheFrontDoesNot() => Assert.Null(ShowMe.Due(Watch(fg: 9, was: 7, ours: true)));

    [Fact]
    public void NoWindowInFrontForAMomentDoesNot() => Assert.Null(ShowMe.Due(Watch(fg: 0, was: 7)));

    [Fact]
    public void ARingLifeShowsOnlyWhereARingMayBeDrawn()
    {
        var life = new RingLife();
        Assert.False(life.Show(true, true, false, 7));
        Assert.False(life.Shown);
        Assert.False(life.Show(true, false, true, 7));
        Assert.False(life.Show(false, false, false, 7));
        Assert.True(life.Show(true, false, false, 7));
        Assert.True(life.Shown);
    }

    [Fact]
    public void ARingLifeJudgesTheWindowItWasDrawnFor()
    {
        var life = new RingLife();
        life.Show(true, false, false, 7);
        Assert.Null(life.Check(Watch(fg: 7, was: 99)));
        Assert.Equal(RingEvent.ForegroundChanged, life.Check(Watch(fg: 8, was: 99)));
    }

    [Fact]
    public void ARingLifeThatIsOverHasNothingToHide()
    {
        var life = new RingLife();
        life.Show(true, false, false, 7);
        Assert.True(life.End());
        Assert.False(life.End());
        Assert.Null(life.Check(Watch(panic: true)));
    }

    [Fact]
    public void ANewRingTakesTheNewWindowAsItsBaseline()
    {
        var life = new RingLife();
        life.Show(true, false, false, 7);
        life.Show(true, false, false, 8);
        Assert.Null(life.Check(Watch(fg: 8)));
    }
}
