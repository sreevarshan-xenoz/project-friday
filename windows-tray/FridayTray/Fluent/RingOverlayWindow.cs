using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shapes;
using FridayTray.Core;
using Brush = System.Windows.Media.Brush;
using Brushes = System.Windows.Media.Brushes;
using FontFamily = System.Windows.Media.FontFamily;
using Rectangle = System.Windows.Shapes.Rectangle;
using TextBlock = System.Windows.Controls.TextBlock;

namespace FridayTray.Fluent;

/// <summary>
/// The ring of "show me where" and of a point ask (switches: show-me, point-ask): a ring round one control of
/// the window in front, with a small label (its name and the one line saying why) above or below it. A
/// transparent, borderless, always-on-top window that takes no focus and no click (WS_EX_TRANSPARENT: a click on
/// the ring goes to the control under it), has no taskbar button and is not in Alt+Tab. It sits at a physical
/// place (<see cref="RingPlan"/>, from <see cref="RingLayout"/>) put there with SetWindowPos, so it lands on the
/// right monitor at any scaling; what is drawn in it is sized in DIPs. It pulses softly (one opacity animation)
/// unless Windows' animations are off; it has no timer: the host closes it after six seconds and when
/// <see cref="ShowMe.Due"/> says so.
/// </summary>
internal sealed class RingOverlayWindow : Window
{
    private readonly TextBlock _title, _reason;
    private readonly Border _label;
    private RingPlan? _plan;

    public RingOverlayWindow(string? name, string? reason)
    {
        Title = "FRIDAY ring";
        WindowStyle = WindowStyle.None;
        AllowsTransparency = true;
        Background = Brushes.Transparent;
        ResizeMode = ResizeMode.NoResize;
        ShowInTaskbar = false;
        ShowActivated = false;
        Topmost = true;
        Focusable = false;
        IsHitTestVisible = false;
        WindowStartupLocation = WindowStartupLocation.Manual;
        // A transparent window with no automation name is skipped by readers; this one only points.
        AutomationProperties.SetName(this, "FRIDAY ring");
        SourceInitialized += (_, _) =>
        {
            var h = new WindowInteropHelper(this).Handle;
            Native.SetWindowLong(h, Native.GWL_EXSTYLE,
                Native.GetWindowLong(h, Native.GWL_EXSTYLE)
                | Native.WS_EX_NOACTIVATE | Native.WS_EX_TOOLWINDOW | Native.WS_EX_TRANSPARENT | Native.WS_EX_LAYERED);
        };

        var (title, why) = ShowMe.Label(name, reason);
        _title = new TextBlock
        {
            Text = title,
            FontFamily = Font(),
            FontSize = 13,
            FontWeight = FontWeights.SemiBold,
            Foreground = Res("Text", Brushes.White),
            TextTrimming = TextTrimming.CharacterEllipsis,
        };
        _reason = new TextBlock
        {
            Text = why ?? "",
            FontFamily = Font(),
            FontSize = 12,
            Foreground = Res("Subtext", Brushes.Gainsboro),
            TextTrimming = TextTrimming.CharacterEllipsis,
            Visibility = why is null ? Visibility.Collapsed : Visibility.Visible,
        };
        var stack = new StackPanel { Children = { _title, _reason } };
        _label = new Border
        {
            Child = stack,
            Padding = new Thickness(10, 6, 10, 7),
            CornerRadius = new CornerRadius(9),
            Background = Res("Ink", Brushes.Black),
            BorderBrush = Res("Ember", Brushes.Crimson),
            BorderThickness = new Thickness(1),
            MaxWidth = 340,
            Visibility = name is null && reason is null ? Visibility.Collapsed : Visibility.Visible,
        };
        // Names the control for a reader that does look at it (nothing is announced: it is not live).
        AutomationProperties.SetName(_label, why is null ? title : title + ". " + why);
        DpiChanged += (_, _) => Layout();
    }

    /// <summary>Whether this ring has a label (a point ask's ring has none: its answer says what the control is).</summary>
    public bool HasLabel => _label.Visibility == Visibility.Visible;

    private static FontFamily Font() =>
        System.Windows.Application.Current?.TryFindResource("DisplayFont") as FontFamily ?? new FontFamily("Segoe UI");

    private static Brush Res(string key, Brush fallback) =>
        System.Windows.Application.Current?.TryFindResource(key) as Brush ?? fallback;

    /// <summary>The label's size in DIPs (0 x 0 when there is none), for <see cref="RingLayout.Plan"/>.</summary>
    public System.Windows.Size LabelSize()
    {
        if (!HasLabel)
            return default;
        _label.Measure(new System.Windows.Size(double.PositiveInfinity, double.PositiveInfinity));
        return _label.DesiredSize;
    }

    /// <summary>Puts the window at the plan's physical place and shows it, without taking the focus.</summary>
    public void Present(RingPlan plan, bool pulse)
    {
        _plan = plan;
        var hwnd = new WindowInteropHelper(this).EnsureHandle();
        // On the right monitor first: a different scaling there changes the window's DPI (DpiChanged lays it out again).
        Place(hwnd, plan.Window);
        Content = Draw(plan, pulse);
        Layout();
        Show();
        Layout();
    }

    private void Layout()
    {
        if (_plan is not { } plan)
            return;
        var hwnd = new WindowInteropHelper(this).Handle;
        if (hwnd == IntPtr.Zero)
            return;
        var scale = VisualTreeHelper.GetDpi(this).DpiScaleX;
        Width = plan.Window.Width / scale;
        Height = plan.Window.Height / scale;
        // WPF rounds the size to whole pixels at the window's own DPI; the plan's place is what is wanted.
        Place(hwnd, plan.Window);
    }

    private static void Place(IntPtr hwnd, PhysicalRect at) =>
        Native.SetWindowPos(hwnd, Native.HWND_TOPMOST, at.X, at.Y, at.Width, at.Height, Native.SWP_NOACTIVATE);

    private Canvas Draw(RingPlan plan, bool pulse)
    {
        var accent = Res("Ember", Brushes.Crimson);
        var ring = new Rectangle
        {
            Width = plan.Ring.Width,
            Height = plan.Ring.Height,
            RadiusX = 8,
            RadiusY = 8,
            Stroke = accent,
            StrokeThickness = RingLayout.Stroke,
            Fill = new SolidColorBrush(System.Windows.Media.Color.FromArgb(0x18, 0xD4, 0x2D, 0x51)),
            IsHitTestVisible = false,
        };
        Canvas.SetLeft(ring, plan.Ring.X);
        Canvas.SetTop(ring, plan.Ring.Y);
        var canvas = new Canvas { Width = plan.Window.Width, Height = plan.Window.Height, IsHitTestVisible = false, Children = { ring } };
        if (plan.Label is { } l && HasLabel)
        {
            _label.Width = l.Width;
            Canvas.SetLeft(_label, l.X);
            Canvas.SetTop(_label, l.Y);
            canvas.Children.Add(_label);
        }
        // Soft pulse: the ring's opacity breathes between full and a little under half. Still when Windows' animations are off.
        if (pulse && SystemParameters.ClientAreaAnimation)
        {
            ring.BeginAnimation(OpacityProperty, new DoubleAnimation(1, 0.45, TimeSpan.FromMilliseconds(900))
            {
                AutoReverse = true,
                RepeatBehavior = RepeatBehavior.Forever,
                EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut },
            });
        }
        return canvas;
    }
}
