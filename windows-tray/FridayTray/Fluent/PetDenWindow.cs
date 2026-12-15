using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using FridayTray.Core;
using Brush = System.Windows.Media.Brush;
using Button = System.Windows.Controls.Button;
using HorizontalAlignment = System.Windows.HorizontalAlignment;
using TextBlock = System.Windows.Controls.TextBlock;

namespace FridayTray.Fluent;

/// <summary>
/// The pet's den (switches pet-life, pet-eggs; FRIDAY Shell's den card): the family as a shelf of still poses, one slot each, in
/// the engine's order. A hatched pet that is not out is a button that brings it out; the one out has a dot; an egg is drawn
/// (no picture) with "later" (put aside, or "take out" when it already is) and, once, "turn". Nothing here asks: a button asks
/// the host, which runs the engine's command and hands the new list back through <see cref="SetEntries"/>. It reads no file, has no timer, and
/// closes with Esc, the corner button or a click elsewhere, as the pet's other cards do.
/// </summary>
internal sealed class PetDenWindow : CardWindow
{
    private static readonly Rect FirstFrame = new(0, 0, 1.0 / DesktopPet.Columns, 1.0 / DesktopPet.Rows);

    private readonly Action<string> _bringOut;
    private readonly Action<PetEggAct, string> _egg;
    private readonly WrapPanel _shelf = new() { HorizontalAlignment = HorizontalAlignment.Left };
    private readonly TextBlock _empty;
    private bool _closing;

    /// <summary>The species on the shelf, in order (for a test and for screen readers).</summary>
    public IReadOnlyList<PetDenEntry> Entries { get; private set; } = [];

    public PetDenWindow(Action<string> bringOut, Action<PetEggAct, string> egg) : base("FRIDAY pet den", "The den", 470)
    {
        _bringOut = bringOut;
        _egg = egg;
        ShowInTaskbar = false;
        Topmost = true;
        WindowStartupLocation = WindowStartupLocation.Manual;
        AutomationProperties.SetName(this, "The den");
        _empty = Note("No pets here yet.");
        Body.Children.Add(_shelf);
        Body.Children.Add(_empty);
        Buttons.Margin = new Thickness(0);
        Closing += (_, _) => _closing = true;
        Deactivated += (_, _) => { if (!_closing) Close(); };
    }

    /// <summary>Draws the family the engine just listed: every slot again (the list is six at most, so nothing is kept).</summary>
    public void SetEntries(IReadOnlyList<PetDenEntry> entries)
    {
        Entries = entries;
        _shelf.Children.Clear();
        _empty.Visibility = entries.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        foreach (var e in entries)
            _shelf.Children.Add(Slot(e));
    }

    private UIElement Slot(PetDenEntry e)
    {
        var slot = new StackPanel { Width = 92, Margin = new Thickness(0, 0, 8, 10), Opacity = e.Active ? 1 : 0.85 };
        var picture = e.Egg ? EggPicture() : (UIElement)new Border { Width = 56, Height = 56, Background = Idle(e.Species) };
        var shown = new Button { Style = (Style)FindResource("IconButton"), Width = 68, Height = 68, Content = picture, HorizontalAlignment = HorizontalAlignment.Center };
        AutomationProperties.SetName(shown, e.Egg ? "An egg" : PetFamily.CanSwitch(e) ? "Bring out " + e.Species : e.Species + ", out now");
        if (PetFamily.CanSwitch(e))
        {
            shown.ToolTip = "Bring out " + e.Species;
            var species = e.Species;
            shown.Click += (_, _) => _bringOut(species);
        }
        else
        {
            // Nothing to do on it: an egg waits, and the one out is out.
            shown.Cursor = System.Windows.Input.Cursors.Arrow;
            shown.Focusable = false;
        }
        slot.Children.Add(shown);
        slot.Children.Add(new TextBlock { Text = PetFamily.Caption(e), FontSize = 13, Foreground = R("Text"), HorizontalAlignment = HorizontalAlignment.Center });
        if (e.Egg)
        {
            var row = new WrapPanel { HorizontalAlignment = HorizontalAlignment.Center };
            AddEggButton(row, PetFamily.LaterLabel(e), PetFamily.Act(e), e);
            if (e.CanTurn)
                AddEggButton(row, "turn", PetEggAct.Turn, e);
            slot.Children.Add(row);
        }
        else
        {
            slot.Children.Add(new TextBlock { Text = PetFamily.Stones(e), FontSize = 12, Foreground = R("Subtext"), HorizontalAlignment = HorizontalAlignment.Center });
        }
        return slot;
    }

    private void AddEggButton(WrapPanel row, string label, PetEggAct act, PetDenEntry e)
    {
        var b = Pill(label);
        b.Margin = new Thickness(2, 4, 2, 0);
        b.Padding = new Thickness(8, 2, 8, 2);
        b.FontSize = 12;
        var species = e.Species;
        b.Click += (_, _) => _egg(act, species);
        row.Children.Add(b);
    }

    /// <summary>The egg as the pet's own window draws it, smaller (FRIDAY Shell: 30 by 40).</summary>
    private UIElement EggPicture()
    {
        var egg = new Border { Width = 30, Height = 40, CornerRadius = new CornerRadius(15), Opacity = 0.8, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        egg.SetResourceReference(Border.BackgroundProperty, "Ember");
        return egg;
    }

    /// <summary>A pet's still pose: the first frame of its idle sheet (the sheets are in the exe already: no art is added for the den).</summary>
    private static Brush Idle(string species)
    {
        var image = new BitmapImage();
        image.BeginInit();
        image.UriSource = new Uri(PetChoice.Resource(species, "idle"));
        image.CacheOption = BitmapCacheOption.OnLoad;
        image.EndInit();
        image.Freeze();
        var brush = new ImageBrush(image) { Stretch = Stretch.Fill, ViewboxUnits = BrushMappingMode.RelativeToBoundingBox, Viewbox = FirstFrame };
        RenderOptions.SetBitmapScalingMode(brush, BitmapScalingMode.HighQuality);
        return brush;
    }
}
