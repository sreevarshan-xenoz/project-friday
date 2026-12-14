using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using FridayTray.Core;
using Brushes = System.Windows.Media.Brushes;
using TextBlock = System.Windows.Controls.TextBlock;

namespace FridayTray.Fluent;

/// <summary>
/// The pet's speech bubble (switch: pet-speech, and pet-agents for the agent lines): one short line in a small
/// rounded pill over the pet. It never takes the focus (a window that is not activated, no Alt-Tab entry) and it is
/// only as large as its words, so it covers no more than they do; it has no animation and no timer, the host takes it
/// away when its time is up. A click on it dismisses it (FRIDAY Shell's: the pet then speaks less); it has no
/// buttons, takes no keys and asks nothing.
/// </summary>
internal sealed class PetSpeechWindow : Window
{
    /// <summary>What it says, as shown.</summary>
    public string Line { get; }

    /// <summary>Closed; the host makes a new one for the next line.</summary>
    public bool IsClosed { get; private set; }

    /// <summary>A click on the bubble: it goes, and the engine is told (it speaks less after that).</summary>
    public event Action? Dismissed;

    public PetSpeechWindow(string line)
    {
        Line = line;
        Title = "FRIDAY pet says";
        WindowStyle = WindowStyle.None;
        AllowsTransparency = true;
        Background = Brushes.Transparent;
        ResizeMode = ResizeMode.NoResize;
        ShowInTaskbar = false;
        ShowActivated = false;
        Topmost = true;
        Focusable = false;
        SizeToContent = SizeToContent.WidthAndHeight;
        WindowStartupLocation = WindowStartupLocation.Manual;
        MaxWidth = 260;

        var text = new TextBlock
        {
            Text = line,
            FontSize = 12.5,
            TextWrapping = TextWrapping.Wrap,
            // Solid and light on dark, like the pet's other badges, so it reads on any wallpaper (the theme's well is see-through).
            Foreground = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0xF2, 0xF2, 0xF2)),
            Focusable = false,
        };
        AutomationProperties.SetName(text, line);
        AutomationProperties.SetHelpText(text, PetSpeech.DismissHint);
        // Polite: a screen reader reads it when it can, without cutting in.
        AutomationProperties.SetLiveSetting(text, AutomationLiveSetting.Polite);
        Content = new Border
        {
            Background = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0x11, 0x13, 0x18)),
            BorderBrush = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0xD4, 0x2D, 0x51)),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(14),
            Padding = new Thickness(12, 7, 12, 7),
            Cursor = System.Windows.Input.Cursors.Hand,
            Child = text,
        };
        AutomationProperties.SetName(this, line);
        Closed += (_, _) => IsClosed = true;
        MouseLeftButtonUp += (_, e) =>
        {
            e.Handled = true;
            Dismissed?.Invoke();
        };
    }

    /// <summary>No focus and no Alt-Tab entry, whatever is clicked.</summary>
    protected override void OnSourceInitialized(EventArgs e)
    {
        base.OnSourceInitialized(e);
        var hwnd = new WindowInteropHelper(this).Handle;
        Native.SetWindowLong(hwnd, Native.GWL_EXSTYLE,
            Native.GetWindowLong(hwnd, Native.GWL_EXSTYLE) | Native.WS_EX_NOACTIVATE | Native.WS_EX_TOOLWINDOW);
    }
}
