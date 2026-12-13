using System.Windows;
using System.Windows.Controls;
using Wpf.Ui.Controls;
using HorizontalAlignment = System.Windows.HorizontalAlignment;
using Orientation = System.Windows.Controls.Orientation;
using TextBlock = System.Windows.Controls.TextBlock;

namespace FridayTray.Fluent;

/// <summary>
/// The desktop pet's right-click menu. Without the <c>pet-ring</c> switch it is
/// two lines (hide it for an hour, turn it off); with it, the ring: the lines
/// of <see cref="FridayTray.Core.PetRing.Items"/>, each with a small hint under
/// its name. Esc, a click elsewhere or a choice closes it; opening it runs nothing.
/// </summary>
internal sealed class PetMenuWindow : CardWindow
{
    public PetMenuWindow(IReadOnlyList<Core.PetRingItem> items, Action<string> run) : base("FRIDAY pet menu", "Pet", items.Any(i => i.Hint != "") ? 250 : 220)
    {
        WindowStartupLocation = WindowStartupLocation.Manual;
        ShowInTaskbar = false;
        Topmost = true;
        foreach (var item in items)
        {
            var b = Pill(item.Label, GlyphFor(item.Id));
            if (item.Hint != "")
            {
                // The name, with what it does or where else it is, under it.
                var lines = new StackPanel();
                lines.Children.Add(new TextBlock { Text = item.Label });
                lines.Children.Add(new TextBlock { Text = item.Hint, FontSize = 11, Foreground = R("Subtext"), TextTrimming = TextTrimming.CharacterEllipsis });
                var row = new StackPanel { Orientation = Orientation.Horizontal };
                row.Children.Add(new SymbolIcon { Symbol = GlyphFor(item.Id), FontSize = 14, Margin = new Thickness(0, 0, 8, 0), VerticalAlignment = VerticalAlignment.Center });
                row.Children.Add(lines);
                b.Content = row;
            }
            b.Margin = new Thickness(0, 0, 0, 8);
            b.HorizontalAlignment = HorizontalAlignment.Stretch;
            b.HorizontalContentAlignment = HorizontalAlignment.Left;
            var id = item.Id;
            b.Click += (_, _) => { Close(); run(id); };
            Body.Children.Add(b);
        }
        Buttons.Margin = new Thickness(0);
        // Closing is set as soon as Close() starts; Deactivated fires again while it runs.
        var closing = false;
        Closing += (_, _) => closing = true;
        Deactivated += (_, _) => { if (!closing) Close(); };
    }

    private static SymbolRegular GlyphFor(string id) => id switch
    {
        Core.PetRing.Screen => SymbolRegular.Desktop24,
        Core.PetRing.Selection => SymbolRegular.TextQuote24,
        Core.PetRing.Hide => SymbolRegular.EyeOff24,
        _ => SymbolRegular.Dismiss24,
    };
}
