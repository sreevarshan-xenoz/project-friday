using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using FridayTray.Core;
using Wpf.Ui.Controls;
using Cursors = System.Windows.Input.Cursors;
using TextBlock = System.Windows.Controls.TextBlock;

namespace FridayTray.Fluent;

/// <summary>
/// The pet's drop card (switch: pet-drop): what the pet caught and only that (a heading, the file names
/// or the first 80 characters of a text or the host and path of a link), "Nothing has been read or sent
/// yet.", and the buttons: Summarise, Explain, What is this? (a file), Ask... and Cancel. Several files:
/// FRIDAY reads one at a time, the one marked >; a click on a name picks another. Cancel, Esc, the corner
/// button and a click elsewhere close it and ask nothing; only a button other than Cancel does anything,
/// and the host asks through the ordinary path. The card reads no file and has no timer.
/// </summary>
internal sealed class PetDropWindow : CardWindow
{
    private readonly PetDropItem _item;
    private readonly List<TextBlock> _names = [];
    private int _pick;
    private bool _closing;

    /// <summary>What the card shows.</summary>
    public PetDropItem Item => _item;

    /// <summary>The file FRIDAY would read (an index into the dropped files).</summary>
    public int Pick => _pick;

    public PetDropWindow(PetDropItem item, Action<PetDropVerb, int> choose) : base("FRIDAY pet: drop", "Caught: " + PetDrop.Head(item), 340)
    {
        _item = item;
        ShowInTaskbar = false;
        Topmost = true;
        AutomationProperties.SetName(this, "Caught: " + PetDrop.Head(item));

        if (item.Kind != PetDropKind.Files)
        {
            var shown = new TextBlock
            {
                Text = PetDrop.Shown(item),
                FontFamily = (System.Windows.Media.FontFamily)FindResource("MonoFont"),
                FontSize = 12.5,
                Foreground = R("Text"),
                TextWrapping = TextWrapping.Wrap,
            };
            Body.Children.Add(Well(shown));
        }
        else
        {
            var names = PetDrop.Names(item);
            for (var i = 0; i < names.Count; i++)
            {
                var index = i;
                var row = new TextBlock
                {
                    FontFamily = (System.Windows.Media.FontFamily)FindResource("MonoFont"),
                    FontSize = 12.5,
                    Foreground = R("Text"),
                    TextTrimming = TextTrimming.CharacterEllipsis,
                    Margin = new Thickness(0, 0, 0, 4),
                    Cursor = Cursors.Hand,
                };
                AutomationProperties.SetName(row, "Use " + names[i]);
                row.MouseLeftButtonUp += (_, _) => Choose(index);
                _names.Add(row);
                Body.Children.Add(row);
            }
            Mark(names);
            if (PetDrop.More(item) > 0)
                Body.Children.Add(new TextBlock { Text = "and " + PetDrop.More(item) + " more", FontSize = 12.5, Foreground = R("Subtext"), Margin = new Thickness(0, 0, 0, 8) });
            if (item.Files.Count > 1)
                Body.Children.Add(Note(PetDrop.OneAtATime, "Subtext"));
        }
        Body.Children.Add(Note(PetDrop.Unread, "Subtext"));

        // Each button, wrapped over lines; Cancel last and the one with focus, so Enter cancels.
        var row2 = new WrapPanel { HorizontalAlignment = System.Windows.HorizontalAlignment.Left };
        foreach (var verb in PetDrop.Verbs(item.Kind))
        {
            var v = verb;
            var b = Pill(PetDrop.Label(v), primary: v == PetDropVerb.Summarise);
            b.Margin = new Thickness(0, 0, 8, 8);
            b.Click += (_, _) =>
            {
                // The host acts first (Ask... opens its box, which takes the keys), then the card goes: closing it first
                // would hand the keys to whatever window was behind, and the box would close at once.
                choose(v, _pick);
                if (!_closing)
                    Close();
            };
            row2.Children.Add(b);
        }
        var cancel = Pill("Cancel");
        cancel.Margin = new Thickness(0, 0, 8, 8);
        cancel.Click += (_, _) => Close();
        row2.Children.Add(cancel);
        Body.Children.Add(row2);
        Buttons.Margin = new Thickness(0);
        Loaded += (_, _) => cancel.Focus();

        // A click elsewhere closes it and asks nothing; closing is set as soon as Close() starts.
        Closing += (_, _) => _closing = true;
        Deactivated += (_, _) => { if (!_closing) Close(); };
    }

    private void Choose(int index)
    {
        _pick = index;
        Mark(PetDrop.Names(_item));
    }

    private void Mark(IReadOnlyList<string> names)
    {
        for (var i = 0; i < _names.Count; i++)
        {
            _names[i].Text = (i == _pick ? "> " : "  ") + names[i];
            _names[i].FontWeight = i == _pick ? FontWeights.Bold : FontWeights.Normal;
        }
    }
}
