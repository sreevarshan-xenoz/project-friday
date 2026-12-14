using System.Windows;
using System.Windows.Automation;
using FridayTray.Core;
using Wpf.Ui.Controls;
using HorizontalAlignment = System.Windows.HorizontalAlignment;

namespace FridayTray.Fluent;

/// <summary>
/// The pet's why card (switch: pet-ring): what went wrong in plain words, with Retry and
/// Close. Close and Retry clear the failure mark (<see cref="Cleared"/>); Esc, the corner
/// button or a click elsewhere only close the card and leave the mark.
/// </summary>
internal sealed class PetWhyWindow : CardWindow
{
    private readonly System.Windows.Controls.TextBlock _why;

    /// <summary>Close or Retry was pressed: the mark goes.</summary>
    public event Action? Cleared;

    public PetWhyWindow(Action retry) : base("FRIDAY pet: why", PetRing.CardHeading, 300)
    {
        ShowInTaskbar = false;
        Topmost = true;
        _why = Note("Looking…", "Text");
        Body.Children.Add(_why);

        var retryButton = Pill("Retry", SymbolRegular.ArrowClockwise24, primary: true);
        retryButton.Margin = new Thickness(0, 0, 12, 0);
        retryButton.Click += (_, _) => { Cleared?.Invoke(); Close(); retry(); };
        var closeButton = Pill("Close", SymbolRegular.Dismiss24);
        closeButton.Click += (_, _) => { Cleared?.Invoke(); Close(); };
        Buttons.HorizontalAlignment = HorizontalAlignment.Left;
        Buttons.Margin = new Thickness(0);
        Buttons.Children.Add(retryButton);
        Buttons.Children.Add(closeButton);
        AutomationProperties.SetName(this, "Why that didn't finish");

        // A click elsewhere closes it and asks nothing; closing is set as soon as Close() starts.
        var closing = false;
        Closing += (_, _) => closing = true;
        Deactivated += (_, _) => { if (!closing) Close(); };
    }

    /// <summary>The reason, once friday-ctl fix-it has said it.</summary>
    public void SetReason(string text) => _why.Text = text;
}
