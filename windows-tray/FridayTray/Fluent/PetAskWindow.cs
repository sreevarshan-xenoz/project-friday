using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using FridayTray.Core;
using TextBlock = System.Windows.Controls.TextBlock;
using TextBox = System.Windows.Controls.TextBox;

namespace FridayTray.Fluent;

/// <summary>
/// The pet's typed-ask box (switch: pet-bubble): one field, "Ask FRIDAY…". Enter hands the text
/// to the host, which asks it through the same path as the ask box and closes this; an empty field
/// sends nothing. Esc, the corner button or a click elsewhere closes it and sends nothing. It takes
/// keys only while it is open.
/// </summary>
internal sealed class PetAskWindow : CardWindow
{
    private readonly TextBox _input;

    public PetAskWindow(Action<string> send, string? placeholder = null) : base("FRIDAY pet ask", PetBubble.BoxName, 300)
    {
        ShowInTaskbar = false;
        Topmost = true;

        var hint = new TextBlock
        {
            Text = placeholder ?? PetBubble.Placeholder,
            FontSize = 14,
            Foreground = R("Faint"),
            VerticalAlignment = VerticalAlignment.Center,
            IsHitTestVisible = false,
            Margin = new Thickness(2, 0, 0, 0),
        };
        _input = new TextBox { Style = (Style)FindResource("BareInput"), FontSize = 14, VerticalAlignment = VerticalAlignment.Center };
        AutomationProperties.SetName(_input, PetBubble.BoxName);
        AutomationProperties.SetHelpText(_input, "Press Enter to ask, Escape to close");
        _input.TextChanged += (_, _) => hint.Visibility = _input.Text.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
        _input.KeyDown += (_, e) =>
        {
            if (e.Key != Key.Enter)
                return;
            e.Handled = true;
            if (PetBubble.Question(_input.Text) is not { } question)
                return;
            Close();
            send(question);
        };
        Body.Children.Add(Well(new Grid { Children = { hint, _input } }));
        // The box is the heading and the field: no buttons row.
        Buttons.Margin = new Thickness(0);

        // A click elsewhere closes it and asks nothing; closing is set as soon as Close() starts.
        var closing = false;
        Closing += (_, _) => closing = true;
        Deactivated += (_, _) => { if (!closing) Close(); };
        Loaded += (_, _) => _input.Focus();
    }
}
