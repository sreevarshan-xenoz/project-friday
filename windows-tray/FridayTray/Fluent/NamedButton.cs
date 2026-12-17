using System.Windows.Automation.Peers;
using Button = System.Windows.Controls.Button;

namespace FridayTray.Fluent;

/// <summary>
/// A button whose name is set with AutomationProperties.Name: what is drawn inside it (an icon
/// glyph, a private-use character a screen reader reads as "?", and a label that repeats the
/// name) is not exposed to UI Automation as separate elements.
/// </summary>
internal sealed class NamedButton : Button
{
    protected override AutomationPeer OnCreateAutomationPeer() => new Peer(this);

    private sealed class Peer(NamedButton owner) : ButtonAutomationPeer(owner)
    {
        protected override List<AutomationPeer>? GetChildrenCore() => null;
    }
}
