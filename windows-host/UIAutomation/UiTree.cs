namespace WindowsHost.UIAutomation;

// The parts of "show me where" that need no Windows: which controls of a
// window are listed, in what order and under which limits, what a pointed-at
// control is told as, and what is never read. They work on IUiNode, so they run
// over a fake tree in tests (this file is compiled into the tray's test
// project too) and over UI Automation in the host (ElementFinder).

/// <summary>A rectangle in screen pixels of the host's DPI context (Per-Monitor v2).</summary>
public readonly record struct UiRect(int X, int Y, int Width, int Height)
{
    public bool IsEmpty => Width <= 0 || Height <= 0;

    public UiRect Intersect(UiRect other)
    {
        var x1 = Math.Max(X, other.X);
        var y1 = Math.Max(Y, other.Y);
        var x2 = Math.Min(X + Width, other.X + other.Width);
        var y2 = Math.Min(Y + Height, other.Y + other.Height);
        return x2 <= x1 || y2 <= y1 ? default : new UiRect(x1, y1, x2 - x1, y2 - y1);
    }

    public int[] ToArray() => [X, Y, Width, Height];
}

/// <summary>One element of an accessibility tree, as the walk below needs it.</summary>
public interface IUiNode
{
    /// <summary>The UI Automation control type's name: "Button", "TabItem", "Edit".</summary>
    string Role { get; }
    string Name { get; }
    bool IsPassword { get; }
    bool IsOffscreen { get; }
    bool IsEnabled { get; }
    UiRect Bounds { get; }
    IUiNode? Parent { get; }
    /// <summary>The children in order, read as they are asked for (a parent with thousands of them is not read whole).</summary>
    IEnumerable<IUiNode> Children();
    bool Same(IUiNode other);
    /// <summary>True once <see cref="Children"/> was read to its end and stopped early because the app dropped an element (its tree was not ready or changed under the read).</summary>
    bool ChildrenCut => false;
}

/// <summary>How much of a window's tree one ask may read.</summary>
public sealed record UiLimits(int MaxControls = 150, int MaxVisited = 2500, int MaxDepth = 30, long BudgetMs = 1500);

/// <summary>A control kept for one ask, with the id the daemon refers to it by.</summary>
public sealed record ListedControl(string Id, string Role, string Name, string Parent, UiRect Bounds, IUiNode Node);

/// <param name="Unsettled">The list is short because the app's tree gave way mid-read (not because a limit was reached): a read a moment later may be whole. It is reported as <c>truncated</c> too.</param>
public sealed record ControlList(List<ListedControl> Controls, bool Truncated, bool Unsettled = false);

public sealed record Neighbour(string Role, string Name);

/// <summary>The control at a point, as told to the model: its place and roles and names around it, never a value.</summary>
public sealed record PointedControl(string Role, string Name, UiRect Bounds, Neighbour? Parent, List<Neighbour> Ancestors, List<Neighbour> Siblings);

public static class UiRoles
{
    // The roles a person points at or asks about, named as FRIDAY's Linux side
    // names them (PageTab, SpinButton) so a model sees one vocabulary.
    private static readonly Dictionary<string, string> Interactive = new()
    {
        ["Button"] = "Button",
        ["SplitButton"] = "Button",
        ["CheckBox"] = "CheckBox",
        ["RadioButton"] = "RadioButton",
        ["ComboBox"] = "ComboBox",
        ["MenuItem"] = "MenuItem",
        ["TabItem"] = "PageTab",
        ["Hyperlink"] = "Link",
        ["ListItem"] = "ListItem",
        ["TreeItem"] = "TreeItem",
        ["Slider"] = "Slider",
        ["Spinner"] = "SpinButton",
    };

    /// <summary>The role a control is listed under, or null when it is not one to list.</summary>
    public static string? Listed(string controlType) => Interactive.GetValueOrDefault(controlType);

    /// <summary>
    /// A role for a pointed-at element: the listed name for the interactive
    /// ones, the control type for the rest (a text box is an "Edit").
    /// </summary>
    public static string Describe(string controlType) => Interactive.GetValueOrDefault(controlType) ?? controlType;

    /// <summary>What a click on a label or an icon inside one of these means: the control.</summary>
    public static bool Clickable(string controlType) =>
        Interactive.ContainsKey(controlType) || controlType is "Edit" or "Document" or "DataItem";
}

public static class UiWalk
{
    /// <summary>The longest a name is kept (the daemon cuts it again).</summary>
    public const int MaxName = 200;

    /// <summary>How many neighbours and ancestors a pointed-at control carries.</summary>
    public const int MaxSiblings = 6;
    public const int MaxAncestors = 8;
    private const int MaxScan = 400;

    /// <summary>
    /// The interactive, named, showing controls of <paramref name="window"/> in
    /// reading order: at most <c>MaxControls</c>, never a password field (it and
    /// what is inside it are not even looked at past the check), never what is
    /// offscreen, nameless, disabled (a plan must not offer what cannot be
    /// clicked; a disabled one's children are still walked) or zero-size once
    /// clipped to the window.
    /// Each carries the name of the nearest named element it sits in. The walk
    /// stops, and says so (<c>Truncated</c>), when a limit is reached.
    /// </summary>
    public static ControlList Controls(IUiNode window, UiLimits limits, Func<long> elapsedMs, CancellationToken cancel = default)
    {
        var kept = new List<ListedControl>();
        var truncated = false;
        var unsettled = false;
        var visited = 0;
        var area = window.Bounds;
        // Depth first, in reading order, one node at a time: the clock and the
        // visit count are checked before every read, so a window with a parent
        // of thousands of children is read as far as the budget goes, not whole.
        // The clock starts when the first node has been read: the first read of
        // an app's tree can take seconds (its accessibility starts up on it),
        // and a budget spent before anything was read would return nothing.
        long? started = null;
        var frames = new Stack<(IEnumerator<IUiNode> Next, string Parent, int Depth, IUiNode Owner)>();
        frames.Push((window.Children().GetEnumerator(), "", 1, window));
        while (frames.Count > 0)
        {
            var (next, parent, depth, owner) = frames.Peek();
            if (cancel.IsCancellationRequested || visited >= limits.MaxVisited || (started is { } t0 && elapsedMs() - t0 > limits.BudgetMs))
            {
                truncated = true;
                break;
            }
            if (!next.MoveNext())
            {
                frames.Pop();
                unsettled |= owner.ChildrenCut;
                continue;
            }
            var node = next.Current;
            visited++;
            started ??= elapsedMs();
            if (node.IsPassword || node.IsOffscreen)
                continue; // and everything inside it
            var role = UiRoles.Listed(node.Role);
            var name = Clean(node.Name);
            if (role is not null && name.Length > 0 && node.IsEnabled)
            {
                var bounds = node.Bounds.Intersect(area);
                if (!bounds.IsEmpty)
                {
                    if (kept.Count >= limits.MaxControls)
                    {
                        truncated = true;
                        break;
                    }
                    kept.Add(new ListedControl($"c{kept.Count + 1}", role, name, parent, bounds, node));
                }
            }
            if (depth < limits.MaxDepth)
                frames.Push((node.Children().GetEnumerator(), name.Length > 0 ? name : parent, depth + 1, node));
        }
        return new ControlList(kept, truncated || unsettled, unsettled);
    }

    /// <summary>
    /// What <paramref name="hit"/> (the smallest element at a point) means, read
    /// within <paramref name="window"/>: null when it is not in that window (or
    /// has no place), <see cref="Secret"/> when it, or something it sits in, is a
    /// password field. A label or icon inside a button is taken for the button.
    /// </summary>
    public static (PointedControl? Found, bool Secret) At(IUiNode hit, IUiNode window)
    {
        // The chain from the element up to the window. An element that does not
        // lead to the window in front is not asked about.
        var chain = new List<IUiNode> { hit };
        var secret = hit.IsPassword;
        var reached = false;
        for (var up = hit.Parent; up is not null && chain.Count < 64; up = up.Parent)
        {
            if (up.Same(window))
            {
                reached = true;
                break;
            }
            secret |= up.IsPassword;
            chain.Add(up);
        }
        if (!reached)
            return (null, false);
        if (secret)
            return (null, true);

        // Up to three levels, to the control a label or icon belongs to.
        var at = 0;
        if (!UiRoles.Clickable(hit.Role))
        {
            for (var i = 1; i < chain.Count && i <= 3; i++)
            {
                if (UiRoles.Clickable(chain[i].Role))
                {
                    at = i;
                    break;
                }
            }
        }
        var node = chain[at];
        var bounds = node.Bounds.Intersect(window.Bounds);
        if (bounds.IsEmpty)
            return (null, false);

        var ancestors = new List<Neighbour>();
        for (var i = at + 1; i < chain.Count && ancestors.Count < MaxAncestors; i++)
        {
            var name = Clean(chain[i].Name);
            if (name.Length > 0)
                ancestors.Add(new Neighbour(UiRoles.Describe(chain[i].Role), name));
        }
        return (
            new PointedControl(
                UiRoles.Describe(node.Role),
                Clean(node.Name),
                bounds,
                ancestors.Count > 0 ? ancestors[0] : null,
                ancestors,
                Siblings(node)),
            false);
    }

    // The named elements beside `node`, nearest first, at most MaxSiblings; a
    // password field is not one of them (not even by its role).
    private static List<Neighbour> Siblings(IUiNode node)
    {
        var near = new List<Neighbour>();
        if (node.Parent is not { } parent)
            return near;
        // Only the first few hundred are looked at: beside a control in a list of thousands is nothing to say.
        var all = parent.Children().Take(MaxScan).ToList();
        var at = -1;
        for (var i = 0; i < all.Count; i++)
        {
            if (all[i].Same(node))
            {
                at = i;
                break;
            }
        }
        if (at < 0)
            return near;
        for (var step = 1; step < all.Count && near.Count < MaxSiblings; step++)
        {
            foreach (var i in new[] { at - step, at + step })
            {
                if (i < 0 || i >= all.Count || near.Count >= MaxSiblings)
                    continue;
                var s = all[i];
                var name = Clean(s.Name);
                if (!s.IsPassword && !s.IsOffscreen && name.Length > 0)
                    near.Add(new Neighbour(UiRoles.Describe(s.Role), name));
            }
        }
        return near;
    }

    /// <summary>A name on one line, at most <see cref="MaxName"/> characters.</summary>
    public static string Clean(string? name)
    {
        if (string.IsNullOrWhiteSpace(name))
            return "";
        var one = string.Join(' ', name.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries));
        return one.Length <= MaxName ? one : one[..MaxName];
    }
}

/// <summary>The replies of the three intents, shaped as the daemon reads them (serialized snake_case).</summary>
public static class UiReply
{
    public static object Place(UiRect r) => new { x = r.X, y = r.Y, width = r.Width, height = r.Height };

    /// <summary>windows.ui_controls: the window, its controls, and whether a limit cut the list short.</summary>
    public static object Controls(string app, string title, UiRect window, ControlList list) => new
    {
        app,
        title,
        window = Place(window),
        controls = list.Controls.Select(c => new
        {
            id = c.Id,
            role = c.Role,
            name = c.Name,
            parent = c.Parent,
            bounds = c.Bounds.ToArray(),
        }),
        truncated = list.Truncated,
    };

    /// <summary>windows.ui_at_point: a password field is only ever <c>{"secret": true}</c>.</summary>
    public static object Point(string app, string title, PointedControl found) => new
    {
        app,
        title,
        bounds = found.Bounds.ToArray(),
        // The host never returns a value: the field is there for the contract,
        // and FRIDAY never sends one.
        element = new { role = found.Role, name = found.Name, value = "" },
        parent = found.Parent is { } p ? new { role = p.Role, name = p.Name } : null,
        ancestors = found.Ancestors.Select(a => new { role = a.Role, name = a.Name }),
        siblings = found.Siblings.Select(n => new { role = n.Role, name = n.Name }),
    };

    public static object Secret() => new { secret = true };
}
