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
/// its menu. With <c>pet-bubble</c> on, a press that is held is reported to
/// the host (which decides whether it listens); while it listens the pet is
/// dimmed, wears a small microphone and cannot be dragged. With <c>pet-living</c>
/// on the window is larger (room for the stretch and a walk to the left: the
/// pet's square sits inside it and the transparent rest passes clicks through)
/// and draws the sheet and cell the host says (a baby, a teen, a walk, a scarf)
/// with the same two animations, only while a move plays. The host decides what
/// each opens and does; the window only draws.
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
    private readonly System.Windows.Controls.Label _sprite;
    private readonly System.Windows.Controls.Border _mark, _mic, _lock, _envelope, _agent;
    // Labels, so that UI Automation sees them (a bare Canvas or Border has no automation peer).
    private readonly System.Windows.Controls.Label _pips, _parcel;
    private readonly System.Windows.Controls.Border[] _dots = new System.Windows.Controls.Border[PetProgress.Pips];
    private readonly Canvas _body = new() { Width = DesktopPet.Size, Height = DesktopPet.Size, Focusable = false };
    private readonly TranslateTransform _walk = new(), _shake = new();
    // The lean toward the pointer (switch pet-gaze): the sprite and the scarf only, tilted about the pet's feet.
    private readonly Canvas _leanHost = new() { Width = DesktopPet.Size, Height = DesktopPet.Size, Focusable = false };
    private readonly RotateTransform _lean = new(0, DesktopPet.Size / 2.0, DesktopPet.Size);
    private int _leanTo;
    private readonly Canvas _scarf = LivingScarf();
    // The egg (the family's active pet until it hatches): a label (so that UI Automation sees it) holding the drawn egg, tilted about its foot.
    private readonly System.Windows.Controls.Label _eggHost;
    private readonly System.Windows.Controls.Border _egg;
    private readonly RotateTransform _eggTilt = new(0, 23, 60);
    private System.Windows.Media.Color _edge;
    private bool _hatching;
    private int _eggGen;
    private readonly PetStroke _stroke = new();
    private PetPose? _pose;
    private PetLook? _look;
    private bool _down, _longDone;
    private int _press, _gen;
    private System.Windows.Point _downAt;

    /// <summary>The window has room for the living pet (switch pet-living): a walk, the stretch, a scarf.</summary>
    public bool Lively { get; }

    /// <summary>Which of FRIDAY's pets this window draws (<see cref="PetChoice"/>): the folder its sheets are read from.</summary>
    public string Species { get; }

    /// <summary>What UI Automation says after the sheet's name: nothing for Cookie, else which pet it is.</summary>
    private string Another => Species == PetChoice.Cookie ? "" : ", " + Species;

    /// <summary>Where the pet's square sits in the window.</summary>
    private double OffX => Lively ? PetLiving.OffsetX : 0;
    private double OffY => Lively ? PetLiving.OffsetY : 0;

    /// <summary>How far left of its place the pet is drawn now (a walk, or where one was stopped).</summary>
    public double WalkX => -_walk.X;

    /// <summary>Where the pet rests (the corner, or where it was dragged): its square's top left, which is what the host remembers.</summary>
    public (double X, double Y) Rest => (Left + OffX, Top + OffY);

    /// <summary>Is the pet being dragged?</summary>
    public bool Dragging { get; private set; }

    /// <summary>A move that plays once has played out.</summary>
    public event Action? MoveEnded;

    /// <summary>The pet was stroked (the pointer travelled over it).</summary>
    public event Action? Stroked;

    /// <summary>A drag began: the host stops whatever was moving.</summary>
    public event Action? DragStarted;

    /// <summary>The left button went down on the pet; the number says which press it is.</summary>
    public event Action<int>? Pressed;

    /// <summary>When a card beside the pet last closed (a click away closes it before the click's own release arrives): a right click right after it is that click, not a poke.</summary>
    public DateTime CardClosedAt { get; private set; } = DateTime.MinValue;

    /// <summary>The left button came up over the pet.</summary>
    public event Action? Released;

    /// <summary>The result parcel (switch pet-progress) was clicked.</summary>
    public event Action? ParcelClicked;

    /// <summary>Something was dropped on the pet (switch pet-drop): what it holds, and how far right of the pet's left edge the pointer was.</summary>
    public event Action<System.Windows.IDataObject, double>? Dropped;

    /// <summary>The middle button went up on the pet (FRIDAY Shell's gesture for the den).</summary>
    public event Action? MiddleClicked;

    /// <summary>Is the egg showing (the family's active pet is one, or it is hatching)?</summary>
    public bool EggShown => _eggHost.Visibility == Visibility.Visible;

    /// <summary>Listening: no drag, dimmed, with the microphone.</summary>
    public bool Talking { get; private set; }

    /// <summary>The private pose (switch pet-etiquette): still, dimmed, eyes shut, with a lock.</summary>
    public bool Private { get; private set; }

    public PetWindow(Action click, Action menu, Action<double, double> moved, bool lively = false, string species = PetChoice.Cookie)
    {
        _click = click;
        _menu = menu;
        _moved = moved;
        Lively = lively;
        Species = species;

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
        Width = lively ? PetLiving.WindowWidth : DesktopPet.Size;
        Height = lively ? PetLiving.WindowHeight : DesktopPet.Size;

        // A Label (not a Border) so that UI Automation sees the sprite: its name, what it is doing and where it is.
        _sprite = new System.Windows.Controls.Label { Background = _brush, Focusable = false, Padding = new Thickness(0), Width = DesktopPet.Size, Height = DesktopPet.Size };
        RenderOptions.SetBitmapScalingMode(_sprite, BitmapScalingMode.HighQuality);
        AutomationProperties.SetName(_sprite, "FRIDAY pet");
        AutomationProperties.SetItemStatus(_sprite, DesktopPet.Sheet(PetPose.Idle) + Another);

        // The failure mark (switch: pet-ring): a still "!" on the pet's top-left corner, a shape
        // and not colour alone. A click on it is a click on the pet.
        _mark = new System.Windows.Controls.Border
        {
            Width = 20,
            Height = 20,
            CornerRadius = new CornerRadius(10),
            Background = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0xE0, 0x43, 0x6B)),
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

        // The listening look (switch: pet-bubble): a small microphone on the top edge, still.
        _mic = new System.Windows.Controls.Border
        {
            Width = 28,
            Height = 28,
            CornerRadius = new CornerRadius(14),
            Background = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0x11, 0x13, 0x18)),
            BorderBrush = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0xD4, 0x2D, 0x51)),
            BorderThickness = new Thickness(2),
            Visibility = Visibility.Collapsed,
            // The microphone glyph of Segoe MDL2 Assets, a text element so that screen readers and UI Automation see it.
            Child = new TextBlock
            {
                Text = "\uE720",
                FontFamily = new System.Windows.Media.FontFamily("Segoe MDL2 Assets"),
                FontSize = 15,
                Foreground = Brushes.White,
                HorizontalAlignment = System.Windows.HorizontalAlignment.Center,
                VerticalAlignment = System.Windows.VerticalAlignment.Center,
            },
        };
        AutomationProperties.SetName(_mic.Child, PetBubble.ListeningName);

        // The private pose's lock (switch: pet-etiquette), bottom right of the pet's square: a shape and a name, still.
        _lock = Badge("\uE72E", System.Windows.Media.Color.FromRgb(0xF2, 0xF2, 0xF2), 24, 22, new CornerRadius(11));
        AutomationProperties.SetName(_lock.Child, PetEtiquette.LockName);
        Canvas.SetLeft(_lock, DesktopPet.Size - 24 - 6);
        Canvas.SetTop(_lock, DesktopPet.Size - 22 - 8);

        // The held approval (switch: pet-approvals): a small envelope at the pet's lower left, FRIDAY Shell's place for it.
        _envelope = Badge("\uE715", System.Windows.Media.Color.FromRgb(0xE8, 0xB0, 0x4F), 34, 24, new CornerRadius(4));
        Canvas.SetLeft(_envelope, 4);
        Canvas.SetTop(_envelope, DesktopPet.Size - 16 - 24);

        // The agent badge (switch: pet-agents): a small round badge at the pet's top right, FRIDAY Shell's place for it (8 px in,
        // 18 px across); a "!" in the warning colour when an agent waits, a number when several do or run, a play mark for one
        // that runs. Drawn with a shape and text, still; a screen reader gets its name.
        _agent = new System.Windows.Controls.Border
        {
            Width = 18,
            Height = 18,
            CornerRadius = new CornerRadius(9),
            Visibility = Visibility.Collapsed,
            Child = new TextBlock
            {
                FontWeight = FontWeights.Bold,
                FontSize = 12,
                HorizontalAlignment = System.Windows.HorizontalAlignment.Center,
                VerticalAlignment = System.Windows.VerticalAlignment.Center,
            },
        };
        Canvas.SetLeft(_agent, DesktopPet.Size - 18 - 8);
        Canvas.SetTop(_agent, 8);

        // Progress (switch: pet-progress): three round pips at the pet's top edge (above it when the window has the room), drawn
        // with shapes; and the result parcel at its lower left, a small box with a ribbon, which takes its own click.
        var row = new Canvas { Width = 43, Height = 11, Focusable = false };
        for (var i = 0; i < _dots.Length; i++)
        {
            _dots[i] = new System.Windows.Controls.Border { Width = 11, Height = 11, CornerRadius = new CornerRadius(6), BorderThickness = new Thickness(2) };
            Canvas.SetLeft(_dots[i], i * 16);
            row.Children.Add(_dots[i]);
        }
        _pips = new System.Windows.Controls.Label { Width = 43, Height = 11, Padding = new Thickness(0), Focusable = false, Visibility = Visibility.Collapsed, Content = row };
        Canvas.SetLeft(_pips, (DesktopPet.Size - 43) / 2);
        Canvas.SetTop(_pips, Lively ? -13 : 2);
        var box = new System.Windows.Controls.Border
        {
            Width = 26,
            Height = 22,
            CornerRadius = new CornerRadius(4),
            Background = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0x11, 0x13, 0x18)),
            BorderBrush = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0xD4, 0x2D, 0x51)),
            BorderThickness = new Thickness(2),
            Child = new Canvas { Width = 22, Height = 18, Focusable = false },
        };
        var ribbon = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0xD4, 0x2D, 0x51));
        ((Canvas)box.Child).Children.Add(new System.Windows.Shapes.Rectangle { Width = 4, Height = 18, Fill = ribbon, RenderTransform = new TranslateTransform(9, 0) });
        ((Canvas)box.Child).Children.Add(new System.Windows.Shapes.Rectangle { Width = 22, Height = 4, Fill = ribbon, RenderTransform = new TranslateTransform(0, 7) });
        _parcel = new System.Windows.Controls.Label
        {
            Width = 26,
            Height = 22,
            Padding = new Thickness(0),
            Focusable = false,
            Visibility = Visibility.Collapsed,
            Cursor = System.Windows.Input.Cursors.Hand,
            Content = box,
        };
        AutomationProperties.SetName(_parcel, PetProgress.ParcelName);
        Canvas.SetLeft(_parcel, 4);
        Canvas.SetTop(_parcel, DesktopPet.Size - 16 - 22);
        // Its own press: it is not a click on the pet, and a drag cannot start from it.
        _parcel.MouseLeftButtonDown += (_, e) => e.Handled = true;
        _parcel.MouseLeftButtonUp += (_, e) =>
        {
            e.Handled = true;
            ParcelClicked?.Invoke();
        };
        // The pet's square: the sprite, the scarf over it, the mark and the microphone. A walk moves all of it.
        Canvas.SetLeft(_mark, 8);
        Canvas.SetTop(_mark, 8);
        Canvas.SetLeft(_mic, (DesktopPet.Size - 28) / 2);
        Canvas.SetTop(_mic, 6);
        _scarf.Visibility = Visibility.Collapsed;
        // The egg, FRIDAY Shell's drawing (desktop/Pet.qml): 46 by 60, fully rounded, the theme's accent at 0.85, a white edge that
        // warms as the hatching nears, two dim spots; 10 px above the pet's foot, in the middle. No picture: shapes only.
        _egg = new System.Windows.Controls.Border
        {
            Width = 46,
            Height = 60,
            CornerRadius = new CornerRadius(23),
            BorderThickness = new Thickness(2),
            BorderBrush = System.Windows.Media.Brushes.Transparent,
            Opacity = 0.85,
            Child = new Canvas { Focusable = false },
        };
        if (System.Windows.Application.Current?.TryFindResource("Ember") is not null)
            _egg.SetResourceReference(System.Windows.Controls.Border.BackgroundProperty, "Ember");
        else
            _egg.Background = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0xD4, 0x2D, 0x51));
        var spot = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0x11, 0x13, 0x18));
        foreach (var (x, y, d) in new[] { (10.0, 14.0, 8.0), (24.0, 30.0, 6.0) })
        {
            var dot = new System.Windows.Shapes.Ellipse { Width = d, Height = d, Fill = spot, Opacity = 0.5 };
            Canvas.SetLeft(dot, x);
            Canvas.SetTop(dot, y);
            ((Canvas)_egg.Child).Children.Add(dot);
        }
        _eggHost = new System.Windows.Controls.Label { Width = 46, Height = 60, Padding = new Thickness(0), Focusable = false, Visibility = Visibility.Collapsed, Content = _egg, RenderTransform = _eggTilt };
        AutomationProperties.SetName(_eggHost, "FRIDAY pet");
        AutomationProperties.SetItemStatus(_eggHost, "egg");
        Canvas.SetLeft(_eggHost, (DesktopPet.Size - 46) / 2);
        Canvas.SetTop(_eggHost, DesktopPet.Size - 10 - 60);
        _leanHost.RenderTransform = _lean;
        _leanHost.Children.Add(_sprite);
        _leanHost.Children.Add(_scarf);
        _body.Children.Add(_leanHost);
        _body.Children.Add(_eggHost);
        _body.Children.Add(_mark);
        _body.Children.Add(_mic);
        _body.Children.Add(_lock);
        _body.Children.Add(_envelope);
        _body.Children.Add(_agent);
        _body.Children.Add(_pips);
        _body.Children.Add(_parcel);
        _body.RenderTransform = new TransformGroup { Children = { _walk, _shake } };
        Canvas.SetLeft(_body, OffX);
        Canvas.SetTop(_body, OffY);
        Content = new Canvas { Width = Width, Height = Height, Children = { _body } };

        // Drops (switch: pet-drop): the window takes none until the host says so (DropOn), and the pet's own drag
        // is a window move, never a drag and drop, so the two cannot be confused.
        DragEnter += OnDrag;
        DragOver += OnDrag;
        Drop += (_, e) =>
        {
            e.Handled = true;
            if (DropOn)
                Dropped?.Invoke(e.Data, Math.Clamp(e.GetPosition(this).X - (OffX - WalkX), 0, DesktopPet.Size));
        };
        MouseLeftButtonDown += (_, e) =>
        {
            _down = true;
            _longDone = false;
            _downAt = e.GetPosition(this);
            Lean(0);
            Pressed?.Invoke(++_press);
        };
        MouseMove += OnMouseMove;
        MouseLeftButtonUp += (_, _) =>
        {
            Released?.Invoke();
            if (!_down)
                return;
            _down = false;
            // A press that listened is not a click.
            if (_longDone)
            {
                _longDone = false;
                return;
            }
            _click();
        };
        MouseLeave += (_, _) =>
        {
            _down = false;
            _stroke.Leave();
            Lean(0);
        };
        MouseRightButtonUp += (_, _) => _menu();
        MouseUp += (_, e) =>
        {
            if (e.ChangedButton == MouseButton.Middle)
                MiddleClicked?.Invoke();
        };
    }

    /// <summary>Does the pet take a drop now? Only while the host says so: the window is no drop target otherwise.</summary>
    public bool DropOn
    {
        get => AllowDrop;
        set => AllowDrop = value;
    }

    private void OnDrag(object sender, System.Windows.DragEventArgs e)
    {
        e.Handled = true;
        e.Effects = DropOn && PetDrop.Formats.Any(f => e.Data.GetDataPresent(f)) ? System.Windows.DragDropEffects.Link : System.Windows.DragDropEffects.None;
    }

    /// <summary>The files, text and links a drop carries (names and text only: no file is opened).</summary>
    public static (string[] Files, string? Text, string[] Urls) ReadDrop(System.Windows.IDataObject data)
    {
        try
        {
            var files = data.GetDataPresent(System.Windows.DataFormats.FileDrop) ? data.GetData(System.Windows.DataFormats.FileDrop) as string[] ?? [] : [];
            var text = data.GetDataPresent(System.Windows.DataFormats.UnicodeText) ? data.GetData(System.Windows.DataFormats.UnicodeText) as string
                : data.GetDataPresent(System.Windows.DataFormats.Text) ? data.GetData(System.Windows.DataFormats.Text) as string : null;
            var urls = new List<string>();
            foreach (var (format, wide) in new[] { ("UniformResourceLocatorW", true), ("UniformResourceLocator", false) })
            {
                if (!data.GetDataPresent(format) || data.GetData(format) is not MemoryStream stream)
                    continue;
                if (PetDrop.DecodeLink(stream.ToArray(), wide) is { } url)
                    urls.Add(url);
            }
            return (files, text, urls.ToArray());
        }
        catch (Exception e) when (e is System.Runtime.InteropServices.COMException or IOException or InvalidOperationException)
        {
            return ([], null, []);
        }
    }

    /// <summary>
    /// The progress pips (switch pet-progress): <paramref name="stage"/> of three lit (0: none shown), named by the
    /// phase for screen readers and the tip; and the result parcel.
    /// </summary>
    public void SetProgress(int stage, string phase, bool parcel)
    {
        _pips.Visibility = stage > 0 ? Visibility.Visible : Visibility.Collapsed;
        var lit = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0xD4, 0x2D, 0x51));
        var dark = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0x11, 0x13, 0x18));
        var rim = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0x8A, 0x8F, 0x9C));
        for (var i = 0; i < _dots.Length; i++)
        {
            _dots[i].Background = i < stage ? lit : dark;
            _dots[i].BorderBrush = i < stage ? lit : rim;
        }
        AutomationProperties.SetName(_pips, PetProgress.Name(stage));
        AutomationProperties.SetItemStatus(_pips, phase);
        _pips.ToolTip = stage > 0 ? PetProgress.Tip(phase) : null;
        _parcel.Visibility = parcel ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>No focus and no Alt-Tab entry, whatever is clicked.</summary>
    protected override void OnSourceInitialized(EventArgs e)
    {
        base.OnSourceInitialized(e);
        var hwnd = new WindowInteropHelper(this).Handle;
        Native.SetWindowLong(hwnd, Native.GWL_EXSTYLE,
            Native.GetWindowLong(hwnd, Native.GWL_EXSTYLE) | Native.WS_EX_NOACTIVATE | Native.WS_EX_TOOLWINDOW);
    }

    /// <summary>Is press number <paramref name="press"/> still down on the pet (not let go, not dragged, the pointer not gone)?</summary>
    public bool StillPressed(int press) => _down && press == _press && Mouse.LeftButton == MouseButtonState.Pressed;

    /// <summary>Is the left button down now, wherever the pointer is (swapped buttons included)?</summary>
    public static bool ButtonDown() => Mouse.LeftButton == MouseButtonState.Pressed;

    /// <summary>The press became a long one that talks (or says why it cannot): letting go is not a click.</summary>
    public void LongPress() => _longDone = true;

    /// <summary>Draws or removes the listening look.</summary>
    public void SetTalking(bool on)
    {
        Talking = on;
        if (on)
            Lean(0);
        _mic.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        _sprite.Opacity = on ? 0.6 : _look?.Opacity ?? 1;
    }

    /// <summary>The switch pet-gaze is on (the host says so on each status tick); off, the pet never leans.</summary>
    public bool GazeOn
    {
        get => _gazeOn;
        set
        {
            _gazeOn = value;
            if (!value)
                Lean(0);
        }
    }

    private bool _gazeOn;

    /// <summary>Does the pet sit still facing you? A walk, a trick or sleep does not (a pose, the plain pet's, always does).</summary>
    private bool Sits => _look is not { } look || PetGaze.Sits(look);

    /// <summary>
    /// Leans the sprite toward the pointer over the pet, once for each whole degree it changes by, from the mouse messages this window
    /// already gets (so only over the pet's own pixels): eased by one WPF animation that ends by itself. Upright when it may not lean.
    /// </summary>
    private void LeanToward(MouseEventArgs e)
    {
        var may = PetGaze.May(GazeOn, SystemParameters.ClientAreaAnimation, Private, EggShown, _envelope.Visibility == Visibility.Visible, Talking, _down, Sits);
        Lean(may ? PetGaze.Lean(e.GetPosition(this).X - (OffX - WalkX), DesktopPet.Size) : 0);
    }

    private void Lean(int degrees)
    {
        if (degrees == _leanTo)
            return;
        _leanTo = degrees;
        if (!SystemParameters.ClientAreaAnimation)
        {
            _lean.BeginAnimation(RotateTransform.AngleProperty, null);
            _lean.Angle = degrees;
            return;
        }
        var ease = new DoubleAnimation(degrees, TimeSpan.FromMilliseconds(PetGaze.EaseMs))
        {
            EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut },
            FillBehavior = FillBehavior.HoldEnd,
        };
        // Done: keep the end value and let the clock go, so nothing holds the window awake.
        ease.Completed += (_, _) =>
        {
            if (_leanTo != degrees)
                return;
            _lean.BeginAnimation(RotateTransform.AngleProperty, null);
            _lean.Angle = degrees;
        };
        Timeline.SetDesiredFrameRate(ease, 30);
        _lean.BeginAnimation(RotateTransform.AngleProperty, ease);
    }

    private void OnMouseMove(object sender, MouseEventArgs e)
    {
        LeanToward(e);
        if (Lively && !_down && !Talking && _stroke.Move(e.GetPosition(this).X, DateTime.UtcNow))
            Stroked?.Invoke();
        if (!_down || Talking || e.LeftButton != MouseButtonState.Pressed)
            return;
        var d = e.GetPosition(this) - _downAt;
        if (Math.Abs(d.X) < SystemParameters.MinimumHorizontalDragDistance && Math.Abs(d.Y) < SystemParameters.MinimumVerticalDragDistance)
            return;
        // A drag, not a click. DragMove returns when the button is let go. A pet that was walking stops
        // where it is and that becomes its place (the window moves by what the walk had moved it).
        _down = false;
        Dragging = true;
        DragStarted?.Invoke();
        StopMoving();
        Left -= WalkX;
        _walk.X = 0;
        try { DragMove(); }
        catch (InvalidOperationException) { return; }
        finally { Dragging = false; }
        _moved(Rest.X, Rest.Y);
    }

    /// <summary>Puts the pet's square at (<paramref name="x"/>, <paramref name="y"/>) (the walk's room and the stretch's are around it).</summary>
    public void PlaceRest(double x, double y)
    {
        Left = x - OffX;
        Top = y - OffY;
    }

    /// <summary>
    /// Stops the move that plays, where it is: the sheet goes back to a still frame, and a walk stays where
    /// it had got to (the pet and its click area are there, and the cards follow).
    /// </summary>
    public void StopMoving()
    {
        _gen++;
        var x = _walk.X;
        _walk.BeginAnimation(TranslateTransform.XProperty, null);
        _walk.X = x;
        _brush.BeginAnimation(ImageBrush.ViewboxProperty, null);
        _brush.Viewbox = Frames[0];
        _look = null;
        _pose = null;
    }

    /// <summary>
    /// Puts a card beside the pet: to its left, its bottom edge level with the pet's, inside
    /// the work area. The card is a window, not a WPF popup menu: a popup would not open from
    /// this focus-less window.
    /// </summary>
    public void Beside(Window card, double extra = 0)
    {
        var area = SystemParameters.WorkArea;
        card.WindowStartupLocation = WindowStartupLocation.Manual;
        card.Closed += (_, _) => CardClosedAt = DateTime.UtcNow;
        // The pet's square as drawn now (a walked pet is not at its place), not the window's edge.
        var petLeft = Left + OffX - WalkX;
        var petBottom = Top + OffY + DesktopPet.Size;
        card.Left = Math.Max(area.Left, petLeft - card.Width - 4 - extra);
        card.Top = area.Top;
        // Its height is known once it is laid out.
        card.Loaded += (_, _) => card.Top = Math.Max(area.Top, Math.Min(petBottom, area.Bottom) - card.ActualHeight);
    }

    /// <summary>
    /// Keeps a card that <see cref="Beside"/> put here level with the pet's bottom edge when its height changes after it opened (the den
    /// fills in when the engine answers), growing upward and staying inside the work area.
    /// </summary>
    public void AlignBottom(Window card)
    {
        var area = SystemParameters.WorkArea;
        var petBottom = Top + OffY + DesktopPet.Size;
        card.Top = Math.Max(area.Top, Math.Min(petBottom, area.Bottom) - card.ActualHeight);
    }

    /// <summary>A small dark badge with one Segoe MDL2 glyph, hidden until asked for (a text element, so that screen readers and UI Automation see it).</summary>
    private static System.Windows.Controls.Border Badge(string glyph, System.Windows.Media.Color edge, double width, double height, CornerRadius corners) => new()
    {
        Width = width,
        Height = height,
        CornerRadius = corners,
        Background = new SolidColorBrush(System.Windows.Media.Color.FromRgb(0x11, 0x13, 0x18)),
        BorderBrush = new SolidColorBrush(edge),
        BorderThickness = new Thickness(2),
        Visibility = Visibility.Collapsed,
        Child = new TextBlock
        {
            Text = glyph,
            FontFamily = new System.Windows.Media.FontFamily("Segoe MDL2 Assets"),
            FontSize = 13,
            Foreground = new SolidColorBrush(edge),
            HorizontalAlignment = System.Windows.HorizontalAlignment.Center,
            VerticalAlignment = System.Windows.VerticalAlignment.Center,
        },
    };

    /// <summary>
    /// The agent badge (switch pet-agents): drawn while <paramref name="on"/> and there is something to say, named for
    /// screen readers ("claude is waiting for you", "2 coding agents are running"). Nothing animates.
    /// </summary>
    public void SetAgents(PetAgentBadge badge, bool on)
    {
        var show = on && badge.Kind != PetAgentKind.None;
        _agent.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
        if (!show)
            return;
        var waiting = badge.Kind == PetAgentKind.Waiting;
        var text = (TextBlock)_agent.Child;
        _agent.Background = new SolidColorBrush(waiting ? System.Windows.Media.Color.FromRgb(0xE8, 0xB0, 0x4F) : System.Windows.Media.Color.FromRgb(0xD4, 0x2D, 0x51));
        var face = PetAgents.Face(badge);
        // A lone runner has no number: a play mark (a glyph of Segoe MDL2 Assets), so that colour is not the only sign.
        text.FontFamily = face == "" ? new System.Windows.Media.FontFamily("Segoe MDL2 Assets") : new System.Windows.Media.FontFamily("Segoe UI");
        text.FontSize = face == "" ? 9 : 12;
        text.Text = face == "" ? "\uE768" : face;
        text.Foreground = waiting ? new SolidColorBrush(System.Windows.Media.Color.FromRgb(0x11, 0x13, 0x18)) : Brushes.White;
        AutomationProperties.SetName(text, badge.Name);
        AutomationProperties.SetItemStatus(text, waiting ? "waiting" : "running");
        _agent.ToolTip = badge.Name;
    }

    /// <summary>
    /// The answer to a poke, once: a flinch is FRIDAY Shell's three steps (6 px left, 6 px right, home), a bob a small hop. It plays
    /// on its own offset, so a walk or a drag is not touched, and only for as long as it takes.
    /// </summary>
    public void Poke(PetPokeReaction reaction)
    {
        _shake.BeginAnimation(TranslateTransform.XProperty, null);
        _shake.BeginAnimation(TranslateTransform.YProperty, null);
        _shake.X = _shake.Y = 0;
        if (reaction == PetPokeReaction.None)
            return;
        var flinch = reaction == PetPokeReaction.Flinch;
        var move = new DoubleAnimationUsingKeyFrames { FillBehavior = FillBehavior.Stop };
        var step = TimeSpan.FromMilliseconds(flinch ? PetPoke.StepMs : PetPoke.BobMs);
        double[] to = flinch ? [-PetPoke.FlinchPx, PetPoke.FlinchPx, 0] : [-PetPoke.BobPx, 0];
        for (var i = 0; i < to.Length; i++)
            move.KeyFrames.Add(new LinearDoubleKeyFrame(to[i], KeyTime.FromTimeSpan(step * (i + 1))));
        Timeline.SetDesiredFrameRate(move, 30);
        _shake.BeginAnimation(flinch ? TranslateTransform.XProperty : TranslateTransform.YProperty, move);
    }

    /// <summary>
    /// Puts a small window (the speech bubble) over the pet, its right edge level with the pet's, inside the work
    /// area; the pet as drawn now (a walked pet is not at its place).
    /// </summary>
    public void Above(Window bubble)
    {
        var area = SystemParameters.WorkArea;
        var width = bubble.ActualWidth > 0 ? bubble.ActualWidth : double.IsNaN(bubble.Width) ? 160 : bubble.Width;
        var height = bubble.ActualHeight > 0 ? bubble.ActualHeight : 36;
        var petLeft = Left + OffX - WalkX;
        bubble.Left = Math.Clamp(petLeft + DesktopPet.Size - width, area.Left, Math.Max(area.Left, area.Right - width));
        bubble.Top = Math.Max(area.Top, Top + OffY - height - 6);
    }

    /// <summary>
    /// Holds (or lets go of) an approval: the envelope at the pet's lower left, still. A click on it is a
    /// click on the pet; the host opens the card.
    /// </summary>
    public void SetHeld(bool on, string kind)
    {
        _envelope.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        AutomationProperties.SetName(_envelope.Child, on ? PetApprovals.EnvelopeName(kind) : "");
    }

    /// <summary>
    /// The private pose: the still frame <paramref name="look"/> says (eyes shut, faint) with the lock,
    /// and nothing else drawn on the pet. Leaving it clears the pose so that the next drawing starts afresh.
    /// </summary>
    public void SetPrivate(bool on, PetLook look)
    {
        if (on)
        {
            Private = true;
            Lean(0);
            _eggHost.Opacity = 0.55;
            _lock.Visibility = Visibility.Visible;
            _mic.Visibility = Visibility.Collapsed;
            _envelope.Visibility = Visibility.Collapsed;
            SetLook(look);
            AutomationProperties.SetItemStatus(_sprite, PetEtiquette.PoseStatus);
            return;
        }
        if (!Private)
            return;
        Private = false;
        _eggHost.Opacity = 1;
        _lock.Visibility = Visibility.Collapsed;
        StopMoving();
        _sprite.Opacity = 1;
        _sprite.RenderTransform = Transform.Identity;
        _sprite.Width = _sprite.Height = DesktopPet.Size;
        Canvas.SetLeft(_sprite, 0);
        Canvas.SetTop(_sprite, 0);
        AutomationProperties.SetItemStatus(_sprite, "");
    }

    /// <summary>How far right of the pet's left edge the pointer is (0 to the pet's size), for a card that must open away from a click.</summary>
    public double PointerFromLeft() => Math.Clamp(Mouse.GetPosition(this).X - (OffX - WalkX), 0, DesktopPet.Size);

    /// <summary>
    /// The egg instead of the pet (the engine's active pet is an egg, or is hatching): the sprite is not drawn, so a click on the
    /// see-through rest still goes to the window under it. <paramref name="warmth"/> (0 to 0.7) is the white of its edge, still.
    /// </summary>
    public void SetEgg(bool on, double warmth)
    {
        _eggHost.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        _sprite.Visibility = on ? Visibility.Collapsed : Visibility.Visible;
        if (!on)
            return;
        Lean(0);
        var edge = System.Windows.Media.Color.FromArgb((byte)Math.Round(Math.Clamp(warmth, 0, 1) * 255), 0xFF, 0xFF, 0xFF);
        if (edge != _edge)
        {
            _edge = edge;
            _egg.BorderBrush = new SolidColorBrush(edge);
        }
        AutomationProperties.SetItemStatus(_eggHost, _hatching ? "hatching" : "egg");
    }

    /// <summary>The egg rocks once (a click on it): three 90 ms steps of 5 degrees about its foot. Not while it hatches, and not with Windows' animations off.</summary>
    public void Wobble()
    {
        if (_hatching || !EggShown || !SystemParameters.ClientAreaAnimation)
            return;
        _eggTilt.BeginAnimation(RotateTransform.AngleProperty, Rock(PetFamily.RockStepMs * 3));
    }

    /// <summary>Is it hatching now (the egg rocks and holds still)?</summary>
    public bool Hatching => _hatching;

    /// <summary>
    /// The hatching: the egg rocks, then holds still until 2.5 s are up (FRIDAY Shell's ceremony), and then <paramref name="done"/> runs:
    /// one WPF animation, no timer. With Windows' animations off there is nothing to wait for and it runs at once (on the dispatcher's next turn).
    /// </summary>
    public void Hatch(Action done)
    {
        _hatching = true;
        var gen = ++_eggGen;
        void Finish()
        {
            if (gen != _eggGen)
                return;
            _hatching = false;
            done();
        }
        if (!SystemParameters.ClientAreaAnimation)
        {
            Dispatcher.BeginInvoke(new Action(Finish));
            return;
        }
        var move = Rock(PetFamily.HoldMs);
        move.Completed += (_, _) => Finish();
        _eggTilt.BeginAnimation(RotateTransform.AngleProperty, move);
    }

    /// <summary>Lets go of a hatching that was cut short (the pet hid, or went): nothing runs when it ends.</summary>
    public void CancelHatch()
    {
        _eggGen++;
        _hatching = false;
        _eggTilt.BeginAnimation(RotateTransform.AngleProperty, null);
        _eggTilt.Angle = 0;
    }

    private static DoubleAnimationUsingKeyFrames Rock(int totalMs)
    {
        var move = new DoubleAnimationUsingKeyFrames { FillBehavior = FillBehavior.Stop, Duration = TimeSpan.FromMilliseconds(totalMs) };
        double[] to = [-PetFamily.RockDegrees, PetFamily.RockDegrees, 0];
        for (var i = 0; i < to.Length; i++)
            move.KeyFrames.Add(new LinearDoubleKeyFrame(to[i], KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(PetFamily.RockStepMs * (i + 1)))));
        // The rest of a long one holds at rest (a key frame at its end keeps the animation that long).
        if (totalMs > PetFamily.RockStepMs * 3)
            move.KeyFrames.Add(new LinearDoubleKeyFrame(0, KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(totalMs))));
        Timeline.SetDesiredFrameRate(move, 30);
        return move;
    }

    /// <summary>The failure mark: drawn while <paramref name="on"/>, still (no animation).</summary>
    public void SetMark(bool on) => _mark.Visibility = on ? Visibility.Visible : Visibility.Collapsed;

    /// <summary>Draws the pose: a still frame at rest, a loop while FRIDAY thinks, one play for a cheer.</summary>
    public void SetPose(PetPose pose)
    {
        if (pose == _pose)
            return;
        _pose = pose;
        _look = null;
        _brush.BeginAnimation(ImageBrush.ViewboxProperty, null);
        _brush.ImageSource = Sheet(DesktopPet.Sheet(pose));
        // What it is doing, for screen readers and UI Automation: the sheet it plays (and which pet, when it is not Cookie).
        AutomationProperties.SetItemStatus(_sprite, DesktopPet.Sheet(pose) + Another);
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
        StopMoving();
        _brush.ImageSource = null;
        if (IsVisible)
            Hide();
    }

    /// <summary>
    /// Draws what the living pet is doing: the sheet and its cell where it lies against the 160 px square
    /// (mirrored when it faces left, a baby smaller about its feet), the scarf over the sitting poses, and
    /// the move as one keyframe animation (a walk also slides the pet). A move that plays once raises
    /// <see cref="MoveEnded"/> when it has played out. The same look twice draws nothing.
    /// </summary>
    public void SetLook(PetLook look)
    {
        if (_look == look)
            return;
        // A new look stops the last one, a walk where it had got to.
        var x = _walk.X;
        _gen++;
        var gen = _gen;
        _walk.BeginAnimation(TranslateTransform.XProperty, null);
        _walk.X = x;
        _brush.BeginAnimation(ImageBrush.ViewboxProperty, null);
        _look = look;
        _pose = null;
        if (!PetGaze.Sits(look))
            Lean(0);
        // What it is doing, for screen readers: the sheet drawn, which way it faces and the scarf (and which pet, when it is not Cookie).
        AutomationProperties.SetItemStatus(_sprite, look.Sheet + (look.Flip ? ", facing left" : "") + (look.Scarf ? ", wearing a scarf" : "") + Another);
        var k = DesktopPet.Size / 160.0;
        var c = look.Cell;
        _sprite.Width = c.W * k;
        _sprite.Height = c.H * k;
        var left = (look.Flip ? PetLiving.Mirror - c.Ox - c.W : c.Ox) * k;
        Canvas.SetLeft(_sprite, left);
        Canvas.SetTop(_sprite, c.Oy * k);
        var group = new TransformGroup();
        if (look.Flip)
            group.Children.Add(new ScaleTransform(-1, 1, c.W * k / 2, 0));
        if (look.Baby)
        {
            var mid = look.Flip ? PetLiving.Mirror - PetLiving.BabyMiddle : PetLiving.BabyMiddle;
            group.Children.Add(new ScaleTransform(PetLiving.BabyK, PetLiving.BabyK, (mid - (look.Flip ? PetLiving.Mirror - c.Ox - c.W : c.Ox)) * k, (PetLiving.BabyBaseline - c.Oy) * k));
            group.Children.Add(new TranslateTransform((look.Flip ? PetLiving.BabyShift : -PetLiving.BabyShift) * k, 0));
        }
        _sprite.RenderTransform = group;
        _sprite.Opacity = Talking ? 0.6 : look.Opacity;
        _brush.ImageSource = Sheet(look.Sheet);
        _brush.Viewbox = Frames[Math.Clamp(look.Frame, 0, Frames.Length - 1)];
        _scarf.Visibility = look.Scarf ? Visibility.Visible : Visibility.Collapsed;
        if (look.Scarf)
        {
            Canvas.SetLeft(_scarf, (look.Flip ? PetLiving.ScarfXLeft : PetLiving.ScarfXRight) * k);
            Canvas.SetTop(_scarf, PetLiving.ScarfY * k);
            _scarf.RenderTransform = new TransformGroup { Children = { new ScaleTransform(look.Flip ? -1 : 1, 1, PetLiving.ScarfW / 2, 0), new ScaleTransform(k, k) } };
        }
        // Windows' "show animations" off: still frames only (and a move that plays once has nothing to wait for).
        if (!look.Playing || !SystemParameters.ClientAreaAnimation)
            return;
        var span = TimeSpan.FromMilliseconds(look.FrameMs * DesktopPet.Frames);
        var move = new RectAnimationUsingKeyFrames
        {
            Duration = span,
            RepeatBehavior = look.Loop ? RepeatBehavior.Forever : new RepeatBehavior(1),
            FillBehavior = FillBehavior.Stop,
        };
        for (var i = 0; i < Frames.Length; i++)
            move.KeyFrames.Add(new DiscreteRectKeyFrame(Frames[i], KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(i * look.FrameMs))));
        // A redraw per frame, not the 60 WPF would otherwise do.
        Timeline.SetDesiredFrameRate(move, Math.Max(1, (int)Math.Round(1000.0 / look.FrameMs)));
        if (!look.Loop)
            move.Completed += (_, _) => { if (gen == _gen) MoveEnded?.Invoke(); };
        _brush.BeginAnimation(ImageBrush.ViewboxProperty, move);
        if (look.WalkTo is { } to)
        {
            // The walk's own slide: along the pet's own window, as long as the sheet. It ends where it was told.
            _walk.X = -to;
            var slide = new DoubleAnimation(x, -to, span) { EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut }, FillBehavior = FillBehavior.Stop };
            Timeline.SetDesiredFrameRate(slide, 30);
            _walk.BeginAnimation(TranslateTransform.XProperty, slide);
        }
    }

    /// <summary>Puts the pet <paramref name="x"/> px left of its place without a move (a walk's end, for a screenshot).</summary>
    public void SetWalkX(double x) => _walk.X = -x;

    /// <summary>Tilts the egg <paramref name="degrees"/> about its foot without a move (a rock's mid-step, for a screenshot).</summary>
    public void SetEggTilt(double degrees) => _eggTilt.Angle = degrees;

    /// <summary>Draws the pet <paramref name="x"/> px to the right of its place without a move (a poke's mid-step, for a screenshot).</summary>
    public void SetPokeOffset(double x) => _shake.X = x;

    /// <summary>The red scarf: the same drawing as FRIDAY Shell's (desktop/Pet.qml), in its 56 by 34 cell: a tail under a soft band, a darker underside line and a knot.</summary>
    private static Canvas LivingScarf()
    {
        System.Windows.Media.Brush Fill(string hex) => (System.Windows.Media.Brush)new BrushConverter().ConvertFromString(hex)!;
        System.Windows.Shapes.Path Shape(string data, string? fill, string stroke, double width) => new()
        {
            Data = Geometry.Parse(data),
            Fill = fill is null ? null : Fill(fill),
            Stroke = Fill(stroke),
            StrokeThickness = width,
            StrokeLineJoin = PenLineJoin.Round,
            StrokeStartLineCap = PenLineCap.Round,
            StrokeEndLineCap = PenLineCap.Round,
        };
        var scarf = new Canvas { Width = PetLiving.ScarfW, Height = PetLiving.ScarfH, Focusable = false };
        AutomationProperties.SetName(scarf, "A red scarf");
        scarf.Children.Add(Shape("M8,10 L19,11 L16.5,25 Q11.5,31 7.5,24 L8,10 Z", "#bf2646", "#8e1b34", 0.8));
        scarf.Children.Add(Shape("M1,3 Q28,15 55,3 L54,7 Q28,23 2,7 L1,3 Z", "#d42d51", "#8e1b34", 0.8));
        scarf.Children.Add(Shape("M4,7.2 Q28,21.5 52,7.2", null, "#9d2040", 1.4));
        scarf.Children.Add(Shape("M8.5,8.5 A5.5,4 0 0 1 19.5,8.5 A5.5,4 0 0 1 8.5,8.5 Z", "#e23a5c", "#8e1b34", 0.8));
        return scarf;
    }

    private BitmapImage Sheet(string name)
    {
        var image = new BitmapImage();
        image.BeginInit();
        image.UriSource = new Uri(PetChoice.Resource(Species, name));
        image.CacheOption = BitmapCacheOption.OnLoad;
        image.EndInit();
        image.Freeze();
        return image;
    }
}
