using Xunit;
using System.Text.Json;
using WindowsHost.IPC;
using WindowsHost.UIAutomation;

namespace FridayTray.Tests;

/// <summary>"Show me where" in the windows host, over a fake accessibility tree (no UI Automation).</summary>
public class HostUiTreeTests
{
    private sealed class Node : IUiNode
    {
        private readonly List<Node> _kids = [];
        public string Role { get; init; } = "Pane";
        public string Name { get; init; } = "";
        public bool IsPassword { get; init; }
        public bool IsOffscreen { get; init; }
        public bool IsEnabled { get; init; } = true;
        public UiRect Bounds { get; init; } = new(0, 0, 800, 600);
        public IUiNode? Parent { get; private set; }
        public int Asked { get; private set; }
        public IEnumerable<IUiNode> Children() { Asked++; return _kids; }
        public bool Same(IUiNode other) => ReferenceEquals(this, other);
        public bool ChildrenCut { get; init; }

        public Node Add(Node kid)
        {
            kid.Parent = this;
            _kids.Add(kid);
            return kid;
        }
    }

    private static Node Window() => new() { Role = "Window", Name = "notes - Notepad", Bounds = new(100, 50, 800, 600) };

    private static Node Btn(string name, int x = 110, int y = 80, int w = 40, int h = 24, string role = "Button") =>
        new() { Role = role, Name = name, Bounds = new(x, y, w, h) };

    private static readonly UiLimits Default = new();

    private static ControlList Walk(Node window, UiLimits? limits = null, Func<long>? clock = null) =>
        UiWalk.Controls(window, limits ?? Default, clock ?? (() => 0));

    [Fact]
    public void InteractiveNamedControlsAreListedInReadingOrderWithTheirParent()
    {
        var w = Window();
        var bar = w.Add(new Node { Role = "ToolBar", Name = "Main", Bounds = new(100, 50, 800, 40) });
        bar.Add(Btn("Save"));
        bar.Add(Btn("Open", 160));
        var pane = w.Add(new Node { Role = "Pane", Bounds = new(100, 100, 800, 500) });
        pane.Add(Btn("Dark mode", 120, 120, 40, 24, "CheckBox"));
        pane.Add(new Node { Role = "Text", Name = "Just a label", Bounds = new(120, 200, 80, 20) });
        pane.Add(new Node { Role = "Edit", Name = "Search", Bounds = new(120, 220, 80, 20) });

        var got = Walk(w);
        Assert.False(got.Truncated);
        Assert.Equal(
            [("c1", "Button", "Save", "Main"), ("c2", "Button", "Open", "Main"), ("c3", "CheckBox", "Dark mode", "")],
            got.Controls.Select(c => (c.Id, c.Role, c.Name, c.Parent)));
    }

    [Fact]
    public void AListThatTheAppsTreeGaveWayInIsCalledTruncatedAndUnsettledNotPresentedAsWhole()
    {
        // The VM pass: the first reads of a cold app returned 8 of 14 controls with no flag.
        var w = Window();
        var bar = w.Add(new Node { Role = "ToolBar", Name = "Main", Bounds = new(100, 50, 800, 40), ChildrenCut = true });
        bar.Add(Btn("Save"));

        var got = Walk(w);
        Assert.Single(got.Controls);
        Assert.True(got.Truncated);
        Assert.True(got.Unsettled);

        var whole = Window();
        whole.Add(Btn("Save"));
        var ok = Walk(whole);
        Assert.False(ok.Truncated);
        Assert.False(ok.Unsettled);
        Assert.True(Serde.ToElement(UiReply.Controls("a", "t", whole.Bounds, got)).GetProperty("truncated").GetBoolean());
    }

    [Fact]
    public void RolesAreNamedAsOnLinuxAndOnlyInteractiveOnesListed()
    {
        var w = Window();
        foreach (var type in new[] { "TabItem", "Spinner", "Hyperlink", "SplitButton", "TreeItem", "ListItem", "Image", "Group", "Document", "DataItem" })
            w.Add(Btn("x", role: type));
        Assert.Equal(
            ["PageTab", "SpinButton", "Link", "Button", "TreeItem", "ListItem"],
            Walk(w).Controls.Select(c => c.Role));
    }

    [Fact]
    public void APasswordFieldAndWhatIsInsideItAreNeverNamedOrListed()
    {
        var w = Window();
        var pw = w.Add(new Node { Role = "Edit", Name = "Password", IsPassword = true, Bounds = new(120, 300, 200, 24) });
        pw.Add(Btn("Show password hunter2", 330, 300, 24, 24));
        w.Add(Btn("Sign in"));

        var got = Walk(w);
        Assert.Equal(["Sign in"], got.Controls.Select(c => c.Name));
        Assert.Equal(0, pw.Asked); // its children were never even asked for
        Assert.DoesNotContain("Password", JsonSerializer.Serialize(UiReply.Controls("notepad", "t", w.Bounds, got)));
    }

    [Fact]
    public void OffscreenNamelessDisabledAndZeroSizeAreSkipped()
    {
        var w = Window();
        var hidden = w.Add(new Node { Role = "Pane", IsOffscreen = true });
        hidden.Add(Btn("Hidden inside"));
        w.Add(new Node { Role = "Button", Name = "Scrolled away", IsOffscreen = true });
        w.Add(Btn(""));
        w.Add(Btn("   "));
        w.Add(Btn("Zero", 110, 80, 0, 24));
        w.Add(Btn("Outside the window", 2000, 2000));
        w.Add(new Node { Role = "Button", Name = "Disabled but named", IsEnabled = false, Bounds = new(110, 90, 40, 24) });
        w.Add(Btn("Kept", 110, 120));

        Assert.Equal(["Kept"], Walk(w).Controls.Select(c => c.Name));
    }

    [Fact]
    public void APlaceIsClippedToTheWindow()
    {
        var w = Window(); // 100,50 800x600
        w.Add(Btn("Half out", 860, 60, 100, 30));
        var c = Walk(w).Controls.Single();
        Assert.Equal(new UiRect(860, 60, 40, 30), c.Bounds);
    }

    [Fact]
    public void AtMostOneHundredFiftyControlsAreListedAndTheCutIsSaid()
    {
        var w = Window();
        for (var i = 0; i < 400; i++)
            w.Add(Btn($"Button {i}", 100 + i % 700, 60 + i % 500));
        var got = Walk(w);
        Assert.Equal(150, got.Controls.Count);
        Assert.True(got.Truncated);
        Assert.Equal("c150", got.Controls[^1].Id);

        var exactly = Window();
        for (var i = 0; i < 150; i++)
            exactly.Add(Btn($"B{i}"));
        Assert.False(Walk(exactly).Truncated);
    }

    [Fact]
    public void TheTimeBudgetStopsAWalkAndFlagsItPartial()
    {
        var w = Window();
        for (var i = 0; i < 10; i++)
            w.Add(Btn($"Item {i}"));
        long now = 0;
        // Every read of a node costs 500 ms: the budget (1.5 s) is spent after a few.
        var got = UiWalk.Controls(w, new UiLimits(BudgetMs: 1500), () => now += 500);
        Assert.True(got.Truncated);
        Assert.InRange(got.Controls.Count, 1, 9);
        Assert.Equal(new[] { "c1", "c2", "c3", "c4", "c5", "c6", "c7", "c8", "c9" }.Take(got.Controls.Count), got.Controls.Select(c => c.Id));
        // And with time to spare everything is read.
        Assert.Equal(10, Walk(w).Controls.Count);
    }

    [Fact]
    public void AParentWithThousandsOfChildrenIsNotReadWhole()
    {
        var read = 0;
        IEnumerable<IUiNode> Endless()
        {
            for (var i = 0; ; i++)
            {
                read++;
                yield return Btn($"B{i}", 100 + i % 700, 60 + i % 500);
            }
        }
        var w = new Lazy(Window(), Endless());
        var got = UiWalk.Controls(w, new UiLimits(MaxVisited: 1000, MaxControls: 150), () => 0);
        Assert.True(got.Truncated);
        Assert.Equal(150, got.Controls.Count);
        Assert.InRange(read, 150, 152);
    }

    // A window whose children are produced as they are asked for.
    private sealed class Lazy(Node inner, IEnumerable<IUiNode> kids) : IUiNode
    {
        public string Role => inner.Role;
        public string Name => inner.Name;
        public bool IsPassword => false;
        public bool IsOffscreen => false;
        public bool IsEnabled => true;
        public UiRect Bounds => inner.Bounds;
        public IUiNode? Parent => null;
        public IEnumerable<IUiNode> Children() => kids;
        public bool Same(IUiNode other) => ReferenceEquals(this, other);
    }

    [Fact]
    public void AHugeTreeStopsAtTheVisitCap()
    {
        var w = Window();
        for (var i = 0; i < 50; i++)
        {
            var pane = w.Add(new Node { Role = "Pane" });
            for (var j = 0; j < 100; j++)
                pane.Add(new Node { Role = "Text", Name = "t" });
        }
        var got = UiWalk.Controls(w, new UiLimits(MaxVisited: 1000), () => 0);
        Assert.True(got.Truncated);
    }

    [Fact]
    public void NamesAreOneLineAndCut()
    {
        var w = Window();
        w.Add(Btn("Use\n  this\tone " + new string('x', 400)));
        var name = Walk(w).Controls.Single().Name;
        Assert.DoesNotContain('\n', name);
        Assert.StartsWith("Use this one xxx", name);
        Assert.Equal(UiWalk.MaxName, name.Length);
    }

    [Fact]
    public void TheControlsReplyIsTheContractJson()
    {
        var w = Window();
        var bar = w.Add(new Node { Role = "ToolBar", Name = "Main" });
        bar.Add(Btn("Save"));
        var json = Serde.ToElement(UiReply.Controls("notepad", "notes - Notepad", w.Bounds, Walk(w)));
        Assert.Equal("notepad", json.GetProperty("app").GetString());
        Assert.Equal("notes - Notepad", json.GetProperty("title").GetString());
        Assert.Equal(100, json.GetProperty("window").GetProperty("x").GetInt32());
        Assert.Equal(800, json.GetProperty("window").GetProperty("width").GetInt32());
        Assert.False(json.GetProperty("truncated").GetBoolean());
        var c = json.GetProperty("controls")[0];
        Assert.Equal("c1", c.GetProperty("id").GetString());
        Assert.Equal("Button", c.GetProperty("role").GetString());
        Assert.Equal("Save", c.GetProperty("name").GetString());
        Assert.Equal("Main", c.GetProperty("parent").GetString());
        Assert.Equal([110, 80, 40, 24], c.GetProperty("bounds").EnumerateArray().Select(b => b.GetInt32()));
    }

    // A toolbar of buttons beside a password field, under a window.
    private static (Node Window, Node Bar, Node Save) Toolbar()
    {
        var w = Window();
        var bar = w.Add(new Node { Role = "ToolBar", Name = "Main", Bounds = new(100, 50, 800, 40) });
        var save = bar.Add(Btn("Save", 160, 60, 40, 24));
        return (w, bar, save);
    }

    [Fact]
    public void ThePointedControlHasItsParentAncestorsAndNearestSiblings()
    {
        var (w, bar, save) = Toolbar();
        var names = new[] { "A", "B", "C", "D", "E", "F", "G", "H" };
        // Save sits at index 0 of the toolbar; add 8 more after it.
        foreach (var n in names)
            bar.Add(Btn(n, 200, 60, 40, 24));
        var (found, secret) = UiWalk.At(save, w);
        Assert.False(secret);
        Assert.NotNull(found);
        Assert.Equal("Button", found.Role);
        Assert.Equal("Save", found.Name);
        Assert.Equal(new UiRect(160, 60, 40, 24), found.Bounds);
        Assert.Equal(new Neighbour("ToolBar", "Main"), found.Parent);
        Assert.Equal(["Main"], found.Ancestors.Select(a => a.Name));
        Assert.Equal(["A", "B", "C", "D", "E", "F"], found.Siblings.Select(s => s.Name));
    }

    [Fact]
    public void APasswordFieldIsSecretWithNothingElse()
    {
        var w = Window();
        var pw = w.Add(new Node { Role = "Edit", Name = "Password", IsPassword = true });
        Assert.Equal((null, true), UiWalk.At(pw, w));
        // Something inside one is secret too.
        var inner = pw.Add(new Node { Role = "Text", Name = "dots" });
        Assert.Equal((null, true), UiWalk.At(inner, w));
    }

    [Fact]
    public void APasswordFieldBesideIsNotASibling()
    {
        var (w, bar, save) = Toolbar();
        bar.Add(new Node { Role = "Edit", Name = "PIN", IsPassword = true, Bounds = new(200, 60, 80, 24) });
        bar.Add(Btn("Print", 300, 60, 40, 24));
        var found = UiWalk.At(save, w).Found!;
        Assert.Equal(["Print"], found.Siblings.Select(s => s.Name));
        Assert.DoesNotContain("PIN", JsonSerializer.Serialize(UiReply.Point("x", "y", found)));
    }

    [Fact]
    public void ALabelInsideAButtonIsTheButton()
    {
        var (w, _, save) = Toolbar();
        var label = save.Add(new Node { Role = "Text", Name = "Save", Bounds = new(165, 62, 30, 18) });
        var found = UiWalk.At(label, w).Found!;
        Assert.Equal("Button", found.Role);
        Assert.Equal(new UiRect(160, 60, 40, 24), found.Bounds);
        Assert.Equal("Main", found.Parent!.Name);
    }

    [Fact]
    public void AnElementOutsideTheWindowInFrontIsNotAsked()
    {
        var (w, _, _) = Toolbar();
        var other = new Node { Role = "Window", Name = "Another" };
        var stray = other.Add(Btn("Stray"));
        Assert.Equal((null, false), UiWalk.At(stray, w));
    }

    [Fact]
    public void AnElementWithNoPlaceInTheWindowIsNotFound()
    {
        var w = Window();
        var ghost = w.Add(Btn("Ghost", 5000, 5000));
        Assert.Equal((null, false), UiWalk.At(ghost, w));
    }

    [Fact]
    public void ThePointReplyIsTheContractJsonAndHasNoValue()
    {
        var (w, _, save) = Toolbar();
        var found = UiWalk.At(save, w).Found!;
        var json = Serde.ToElement(UiReply.Point("notepad", "notes - Notepad", found));
        Assert.Equal([160, 60, 40, 24], json.GetProperty("bounds").EnumerateArray().Select(b => b.GetInt32()));
        var element = json.GetProperty("element");
        Assert.Equal("Button", element.GetProperty("role").GetString());
        Assert.Equal("Save", element.GetProperty("name").GetString());
        Assert.Equal("", element.GetProperty("value").GetString());
        Assert.Equal("ToolBar", json.GetProperty("parent").GetProperty("role").GetString());
        Assert.Equal(JsonValueKind.Array, json.GetProperty("ancestors").ValueKind);
        Assert.Equal(JsonValueKind.Array, json.GetProperty("siblings").ValueKind);
        Assert.Equal("{\"secret\":true}", Serde.ToElement(UiReply.Secret()).GetRawText());
    }
}
