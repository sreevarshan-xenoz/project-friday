using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using FridayTray.Core;
using Wpf.Ui.Controls;
using Cursors = System.Windows.Input.Cursors;
using FontFamily = System.Windows.Media.FontFamily;
using HorizontalAlignment = System.Windows.HorizontalAlignment;
using Orientation = System.Windows.Controls.Orientation;
using TextBlock = System.Windows.Controls.TextBlock;
using VerticalAlignment = System.Windows.VerticalAlignment;

namespace FridayTray.Fluent;

/// <summary>
/// The pet's approval card (switch: pet-approvals): a word for the kind of step, the step exactly as
/// the agent gave it, and two buttons. Deny says no. Yes is a hold, never a click: greyed for
/// <see cref="PetApprovals.ArmAfter"/> after the card opens, then <see cref="PetApprovals.HoldFor"/> of
/// pressing while the button fills; letting go, moving off it or losing focus starts it over. It is no
/// Tab stop, no key presses it and it has no UI Automation action, so only the pointer can approve. The
/// card decides nothing on its own: Esc, the corner button and a click elsewhere only close it, and the
/// host answers through the callbacks (it checks the question is still the one shown).
/// </summary>
internal sealed class PetApprovalWindow : CardWindow
{
    private readonly System.Windows.Controls.Label _yes;
    private readonly System.Windows.Shapes.Rectangle _fill;
    private readonly PetApproval _approval;
    private readonly Action<PetApproval> _approve;
    private bool _armed;
    private int _armGen, _holdGen;

    /// <summary>Has the card been open long enough for Yes to be pressed?</summary>
    public bool Armed => _armed;

    /// <summary>The question the card shows.</summary>
    public PetApproval Approval => _approval;

    public PetApprovalWindow(PetApproval approval, int behind, Action<PetApproval> deny, Action<PetApproval> approve)
        : base("FRIDAY pet: approval", "Approval waiting", 380)
    {
        _approval = approval;
        _approve = approve;
        ShowInTaskbar = false;
        Topmost = true;
        var kind = PetApprovals.Kind(approval.Step);
        AutomationProperties.SetName(this, PetApprovals.CardName(kind));

        // The kind as a word in an outline, never colour alone.
        var kindPill = new Border
        {
            BorderBrush = R("Warn"),
            BorderThickness = new Thickness(2),
            CornerRadius = new CornerRadius(14),
            Padding = new Thickness(10, 3, 10, 3),
            HorizontalAlignment = HorizontalAlignment.Left,
            Margin = new Thickness(0, 0, 0, 10),
            Child = new TextBlock { Text = kind, FontWeight = FontWeights.Bold, FontSize = 12.5, Foreground = R("Text") },
        };
        AutomationProperties.SetName(kindPill, "Kind of step");
        Body.Children.Add(kindPill);
        var who = approval.Agent + (string.IsNullOrEmpty(approval.Folder) ? "" : " · " + approval.Folder);
        Body.Children.Add(new TextBlock
        {
            Text = who,
            FontSize = 12.5,
            Foreground = R("Subtext"),
            TextTrimming = TextTrimming.CharacterEllipsis,
            Margin = new Thickness(0, 0, 0, 2),
        });
        Body.Children.Add(new TextBlock { Text = approval.Agent + " wants to run:", FontSize = 12.5, Foreground = R("Subtext"), Margin = new Thickness(0, 0, 0, 6) });

        // The step exactly as given; a long one scrolls, and says so.
        var step = new TextBlock
        {
            Text = approval.Step,
            FontFamily = (FontFamily)FindResource("MonoFont"),
            FontSize = 12.5,
            Foreground = R("Text"),
            TextWrapping = TextWrapping.Wrap,
        };
        AutomationProperties.SetName(step, "Step");
        var scroll = new ScrollViewer { MaxHeight = 150, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Content = step };
        Body.Children.Add(Well(scroll));
        var more = new TextBlock { Text = PetApprovals.More, FontSize = 12.5, Foreground = R("Warn"), Visibility = Visibility.Collapsed, Margin = new Thickness(0, 0, 0, 8) };
        scroll.SizeChanged += (_, _) => more.Visibility = scroll.ExtentHeight > scroll.ViewportHeight + 1 ? Visibility.Visible : Visibility.Collapsed;
        Body.Children.Add(more);
        if (!string.IsNullOrEmpty(approval.Why))
        {
            var why = new TextBlock { Text = approval.Why, FontSize = 12.5, Foreground = R("Subtext"), TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 0, 0, 8) };
            AutomationProperties.SetName(why, "Reason");
            Body.Children.Add(why);
        }
        if (behind > 0)
            Body.Children.Add(new TextBlock
            {
                Text = behind == 1 ? "1 more waits after this one." : behind + " more wait after this one.",
                FontSize = 12.5,
                Foreground = R("Subtext"),
                Margin = new Thickness(0, 0, 0, 8),
            });

        var denyButton = Pill(PetApprovals.Deny);
        denyButton.Margin = new Thickness(0, 0, 12, 0);
        denyButton.Click += (_, _) => { Close(); deny(approval); };
        Loaded += (_, _) => { denyButton.Focus(); Arm(); };

        // Yes: a label (UI Automation sees it, with no way to press it), filled left to right while it is held.
        _fill = new System.Windows.Shapes.Rectangle
        {
            Fill = R("Warn"),
            Opacity = 0.35,
            RadiusX = 16,
            RadiusY = 16,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            RenderTransformOrigin = new System.Windows.Point(0, 0.5),
            RenderTransform = new ScaleTransform(0, 1),
            IsHitTestVisible = false,
        };
        var row = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, IsHitTestVisible = false };
        row.Children.Add(new TextBlock { Text = "Yes", FontWeight = FontWeights.Bold, FontSize = 13.5, Foreground = R("Text"), Margin = new Thickness(0, 0, 8, 0), VerticalAlignment = VerticalAlignment.Center });
        row.Children.Add(new TextBlock { Text = "hold to approve", FontSize = 12.5, Foreground = R("Subtext"), VerticalAlignment = VerticalAlignment.Center });
        _yes = new System.Windows.Controls.Label
        {
            Focusable = false,
            Padding = new Thickness(16, 6, 16, 6),
            MinHeight = 32,
            Opacity = 0.45,
            Cursor = Cursors.No,
            Background = R("Well"),
            BorderBrush = R("Subtext"),
            BorderThickness = new Thickness(2),
            Content = new Grid { Children = { _fill, row } },
        };
        AutomationProperties.SetName(_yes, PetApprovals.YesName);
        _yes.MouseLeftButtonDown += (_, e) => { e.Handled = true; BeginHold(); };
        _yes.MouseLeftButtonUp += (_, _) => Restart();
        _yes.MouseLeave += (_, _) => Restart();

        Buttons.HorizontalAlignment = HorizontalAlignment.Left;
        Buttons.Margin = new Thickness(0, 4, 0, 0);
        Buttons.Children.Add(denyButton);
        Buttons.Children.Add(_yes);
        var hint = Note(PetApprovals.HoldHint, "Subtext");
        hint.Margin = new Thickness(0, 12, 0, 0);
        Body.Children.Add(hint);

        // A click elsewhere closes it and decides nothing; losing focus starts the hold over. Closing is set as soon as Close() starts.
        var closing = false;
        Closing += (_, _) => { closing = true; _armGen++; _holdGen++; };
        Deactivated += (_, _) => { Restart(); if (!closing) Close(); };
    }

    /// <summary>The 0.6 seconds after the card opens: Yes is greyed, and a press does nothing. One animation, no timer.</summary>
    private void Arm()
    {
        var gen = ++_armGen;
        var wait = new DoubleAnimation(0.45, 0.45, PetApprovals.ArmAfter) { FillBehavior = FillBehavior.Stop };
        wait.Completed += (_, _) =>
        {
            if (gen != _armGen || IsClosed)
                return;
            _armed = true;
            _yes.Opacity = 1;
            _yes.BorderBrush = R("Warn");
            _yes.Cursor = Cursors.Hand;
        };
        _yes.BeginAnimation(OpacityProperty, wait);
    }

    /// <summary>Presses Yes: the fill runs for the hold time, and only an unbroken press to the end counts.</summary>
    private void BeginHold()
    {
        if (!_armed || IsClosed)
            return;
        var gen = ++_holdGen;
        var fill = new DoubleAnimation(0, 1, PetApprovals.HoldFor) { FillBehavior = FillBehavior.HoldEnd };
        Timeline.SetDesiredFrameRate(fill, 30);
        fill.Completed += (_, _) =>
        {
            // Let go, moved off, or started over meanwhile: nothing is approved.
            if (gen != _holdGen || IsClosed || !_yes.IsMouseOver || Mouse.LeftButton != MouseButtonState.Pressed)
                return;
            _approve(_approval);
        };
        ((ScaleTransform)_fill.RenderTransform).BeginAnimation(ScaleTransform.ScaleXProperty, fill);
    }

    /// <summary>Letting go, moving off Yes or losing focus: the fill goes back to nothing and the hold must begin again.</summary>
    private void Restart()
    {
        _holdGen++;
        var scale = (ScaleTransform)_fill.RenderTransform;
        scale.BeginAnimation(ScaleTransform.ScaleXProperty, null);
        scale.ScaleX = 0;
    }
}
