using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using FridayTray.Core;
using Brushes = System.Windows.Media.Brushes;
using MouseEventArgs = System.Windows.Input.MouseEventArgs;

namespace FridayTray.Fluent;

/// <summary>
/// The desktop pet: Cookie's sprite sheet in a small transparent window that
/// is always on top, has no taskbar button and never takes focus. The window
/// is just the sprite's square and a see-through pixel lets a click go to
/// what is underneath. One keyframe animation steps through the sheet's 48
/// frames at 8 a second, only while a move is playing; at rest the pet is one
/// still frame and nothing redraws. A click asks (or, while it holds the
/// failure mark, opens the why card), a drag moves it, a right click opens
/// its menu. The host decides what each opens; the window only draws.
/// </summary>
internal sealed class PetWindow : Window
{
    private static readonly Rect[] Frames = Enumerable.Range(0, DesktopPet.Frames)
        .Select(i => DesktopPet.Frame(i))
        .Select(f => new Rect(f.X, f.Y, f.W, f.H))
        .ToArray();

    private readonly ImageBrush _brush = new()
    {
        Stretch = Stretch.Fill,
        ViewboxUnits = BrushMappingMode.RelativeToBoundingBox,
        Viewbox = Frames[0],
    };

    private readonly Action _click, _menu;
    private readonly Action<double, double> _moved;
    private readonly System.Windows.Controls.Border _mark;
    private PetPose? _pose;
    private bool _down;
    private System.Windows.Point _downAt;

    public PetWindow(Action click, Action menu, Action<double, double> moved)
    {
        _click = click;
        _menu = menu;
        _moved = moved;

        Title = "FRIDAY pet";
        WindowStyle = WindowStyle.None;
        AllowsTransparency = true;
        Background = Brushes.Transparent;
        ResizeMode = ResizeMode.NoResize;
        ShowInTaskbar = false;
        ShowActivated = false;
        Topmost = true;
        Focusable = false;
        WindowStartupLocation = WindowStartupLocation.Manual;
        Width = Height = DesktopPet.Size;

        var sprite = new System.Windows.Controls.Border { Background = _brush, Focusable = false };
        RenderOptions.SetBitmapScalingMode(sprite, BitmapScalingMode.HighQuality);
        AutomationProperties.SetName(sprite, "FRIDAY pet");

        // The failure mark (switch: pet-ring): a still "!" on the pet's top-left corner, a shape
        // and not colour alone. A click on it is a click on the pet.
        _mark = new System.Windows.Controls.Border
        {
            Width = 20,
            Height = 20,
            CornerRadius = new CornerRadius(10),
            Background = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0xE0, 0x43, 0x6B)),
            HorizontalAlignment = System.Windows.HorizontalAlignment.Left,
            VerticalAlignment = System.Windows.VerticalAlignment.Top,
            Margin = new Thickness(8),
            Visibility = Visibility.Collapsed,
            Child = new TextBlock
            {
                Text = "!",
                FontWeight = FontWeights.Bold,
                FontSize = 13,
                Foreground = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0x10, 0x10, 0x10)),
                HorizontalAlignment = System.Windows.HorizontalAlignment.Center,
                VerticalAlignment = System.Windows.VerticalAlignment.Center,
            },
        };
        AutomationProperties.SetName(_mark, PetRing.MarkName);
        Content = new Grid { Children = { sprite, _mark } };

        MouseLeftButtonDown += (_, e) => { _down = true; _downAt = e.GetPosition(this); };
        MouseMove += OnMouseMove;
        MouseLeftButtonUp += (_, _) =>
        {
            if (!_down)
                return;
            _down = false;
            _click();
        };
        MouseLeave += (_, _) => _down = false;
        MouseRightButtonUp += (_, _) => _menu();
    }

    /// <summary>No focus and no Alt-Tab entry, whatever is clicked.</summary>
    protected override void OnSourceInitialized(EventArgs e)
    {
        base.OnSourceInitialized(e);
        var hwnd = new WindowInteropHelper(this).Handle;
        Native.SetWindowLong(hwnd, Native.GWL_EXSTYLE,
            Native.GetWindowLong(hwnd, Native.GWL_EXSTYLE) | Native.WS_EX_NOACTIVATE | Native.WS_EX_TOOLWINDOW);
    }

    private void OnMouseMove(object sender, MouseEventArgs e)
    {
        if (!_down || e.LeftButton != MouseButtonState.Pressed)
            return;
        var d = e.GetPosition(this) - _downAt;
        if (Math.Abs(d.X) < SystemParameters.MinimumHorizontalDragDistance && Math.Abs(d.Y) < SystemParameters.MinimumVerticalDragDistance)
            return;
        // A drag, not a click. DragMove returns when the button is let go.
        _down = false;
        try { DragMove(); }
        catch (InvalidOperationException) { return; }
        _moved(Left, Top);
    }

    /// <summary>
    /// Puts a card beside the pet: to its left, its bottom edge level with the pet's, inside
    /// the work area. The card is a window, not a WPF popup menu: a popup would not open from
    /// this focus-less window.
    /// </summary>
    public void Beside(Window card)
    {
        var area = SystemParameters.WorkArea;
        card.WindowStartupLocation = WindowStartupLocation.Manual;
        card.Left = Math.Max(area.Left, Left - card.Width - 4);
        card.Top = area.Top;
        // Its height is known once it is laid out.
        card.Loaded += (_, _) => card.Top = Math.Max(area.Top, Math.Min(Top + Height, area.Bottom) - card.ActualHeight);
    }

    /// <summary>The failure mark: drawn while <paramref name="on"/>, still (no animation).</summary>
    public void SetMark(bool on) => _mark.Visibility = on ? Visibility.Visible : Visibility.Collapsed;

    /// <summary>Draws the pose: a still frame at rest, a loop while FRIDAY thinks, one play for a cheer.</summary>
    public void SetPose(PetPose pose)
    {
        if (pose == _pose)
            return;
        _pose = pose;
        _brush.BeginAnimation(ImageBrush.ViewboxProperty, null);
        _brush.ImageSource = Sheet(pose);
        _brush.Viewbox = Frames[0];
        // Windows' "show animations" off: still frames only.
        if (pose == PetPose.Idle || !SystemParameters.ClientAreaAnimation)
            return;
        var move = new RectAnimationUsingKeyFrames
        {
            Duration = PetMood.Cheer,
            RepeatBehavior = pose == PetPose.Think ? RepeatBehavior.Forever : new RepeatBehavior(1),
            FillBehavior = FillBehavior.Stop,
        };
        for (var i = 0; i < Frames.Length; i++)
            move.KeyFrames.Add(new DiscreteRectKeyFrame(Frames[i], KeyTime.FromTimeSpan(TimeSpan.FromSeconds(i / (double)DesktopPet.FramesPerSecond))));
        // 8 redraws a second, not the 60 WPF would otherwise do.
        Timeline.SetDesiredFrameRate(move, DesktopPet.FramesPerSecond);
        if (pose == PetPose.Happy)
            move.Completed += (_, _) => { if (_pose == PetPose.Happy) { _pose = null; SetPose(PetPose.Idle); } };
        _brush.BeginAnimation(ImageBrush.ViewboxProperty, move);
    }

    /// <summary>Hides it: the animation stops and the sheet is let go.</summary>
    public void Conceal()
    {
        _pose = null;
        _brush.BeginAnimation(ImageBrush.ViewboxProperty, null);
        _brush.ImageSource = null;
        if (IsVisible)
            Hide();
    }

    private static BitmapImage Sheet(PetPose pose)
    {
        var image = new BitmapImage();
        image.BeginInit();
        image.UriSource = new Uri($"pack://application:,,,/friday-tray;component/Fluent/Pets/cookie/{DesktopPet.Sheet(pose)}.png");
        image.CacheOption = BitmapCacheOption.OnLoad;
        image.EndInit();
        image.Freeze();
        return image;
    }
}
