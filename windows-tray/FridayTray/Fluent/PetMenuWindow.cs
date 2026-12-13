using System.Windows;
using Wpf.Ui.Controls;

namespace FridayTray.Fluent;

/// <summary>The desktop pet's right-click menu: hide it for an hour, or turn it off. Esc, a click elsewhere or a choice closes it.</summary>
internal sealed class PetMenuWindow : CardWindow
{
    public PetMenuWindow(Action hideForAnHour, Action turnOff) : base("FRIDAY pet", "Pet", 220)
    {
        WindowStartupLocation = WindowStartupLocation.Manual;
        ShowInTaskbar = false;
        Topmost = true;
        void Row(string text, SymbolRegular icon, Action run)
        {
            var b = Pill(text, icon);
            b.Margin = new Thickness(0, 0, 0, 8);
            b.HorizontalAlignment = System.Windows.HorizontalAlignment.Stretch;
            b.Click += (_, _) => { Close(); run(); };
            Body.Children.Add(b);
        }
        Row("Hide for an hour", SymbolRegular.EyeOff24, hideForAnHour);
        Row("Turn the pet off", SymbolRegular.Dismiss24, turnOff);
        Buttons.Margin = new Thickness(0);
        // Closing is set as soon as Close() starts; Deactivated fires again while it runs.
        var closing = false;
        Closing += (_, _) => closing = true;
        Deactivated += (_, _) => { if (!closing) Close(); };
    }
}
