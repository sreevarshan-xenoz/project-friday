using System.ComponentModel;
using System.Windows;
using FridayTray.Core;
using Wpf.Ui.Appearance;
using WpfBrushes = System.Windows.Media.Brushes;
using WpfColor = System.Windows.Media.Color;
using WpfColors = System.Windows.Media.Colors;
using WpfSystemColors = System.Windows.SystemColors;

namespace FridayTray.Fluent;

/// <summary>
/// The WPF side of the tray: the windows are WPF (animation, glass, Fluent
/// controls through WPF-UI) while the tray icon, hotkeys and message loop stay
/// WinForms. WinForms' loop pumps the WPF windows' messages too; this sets up
/// the shared resources once and shows a window so it gets keyboard input.
/// </summary>
internal static class FluentApp
{
    public static event Action? ThemeChanged;

    private static Wpf.Ui.Markup.ThemesDictionary? _themes;
    private static ApplicationTheme _activeTheme = ApplicationTheme.Dark;
    private static ResourceDictionary? _palette, _ember, _highContrast, _textScale;

    public static void Init()
    {
        if (System.Windows.Application.Current is not null)
            return;
        var app = new System.Windows.Application { ShutdownMode = ShutdownMode.OnExplicitShutdown };
        _themes = new Wpf.Ui.Markup.ThemesDictionary { Theme = ApplicationTheme.Dark };
        app.Resources.MergedDictionaries.Add(_themes);
        app.Resources.MergedDictionaries.Add(new Wpf.Ui.Markup.ControlsDictionary());

        SystemParameters.StaticPropertyChanged += OnSystemParametersChanged;
        ApplyTheme();
    }

    private static void OnSystemParametersChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName is not (null or "" or nameof(SystemParameters.HighContrast)))
            return;
        var app = System.Windows.Application.Current;
        if (app is null)
            return;
        if (app.Dispatcher.CheckAccess())
            ApplyTheme();
        else
            app.Dispatcher.BeginInvoke((Action)ApplyTheme);
    }

    private static IReadOnlyDictionary<string, string> LoadEnv()
    {
        try { return EnvFile.Load(Paths.ForCurrentUser().EnvFile); }
        catch (Exception) { return new Dictionary<string, string>(); }
    }

    /// <summary>The palette friday.env names (FRIDAY_PALETTE); Core when it
    /// names none or can't be read.</summary>
    public static string ChosenPalette() => AppSettings.PaletteName(LoadEnv());

    /// <summary>The text size percent friday.env names (FRIDAY_TEXT_SCALE); 100 when unset or invalid.</summary>
    public static int ChosenTextScale() => AppSettings.TextScalePercent(LoadEnv());

    /// <summary>Whether FRIDAY follows Windows high contrast (FRIDAY_HIGH_CONTRAST); true unless "0".</summary>
    public static bool ChosenHighContrastFollow() => AppSettings.HighContrastFollowOn(LoadEnv());

    /// <summary>Applies the active palette, high-contrast theme and text scale from friday.env.</summary>
    public static void ApplyTheme() =>
        ApplyTheme(ChosenPalette(), ChosenTextScale(), ChosenHighContrastFollow());

    /// <summary>Puts a palette in place: its colours, then Ember.xaml's
    /// brushes built from them. Windows opened after this use it; open ones
    /// keep theirs unless bound via DynamicResource.</summary>
    public static void ApplyPalette(string name) =>
        ApplyTheme(name, ChosenTextScale(), ChosenHighContrastFollow());

    public static void ApplyTheme(string name, int textScalePercent, bool followHighContrast)
    {
        var app = System.Windows.Application.Current;
        if (app is null)
            return;

        var decision = AppSettings.ResolveTheme(name, SystemParameters.HighContrast, followHighContrast);
        var highContrast = decision.Kind == ThemeKind.SystemHighContrast;
        var palette = AppSettings.PaletteColours(decision.PaletteName);

        var targetTheme = highContrast ? ApplicationTheme.HighContrast : ApplicationTheme.Dark;
        if (_themes is not null && _activeTheme != targetTheme)
        {
            var idx = app.Resources.MergedDictionaries.IndexOf(_themes);
            _themes = new Wpf.Ui.Markup.ThemesDictionary { Theme = targetTheme };
            _activeTheme = targetTheme;
            if (idx >= 0)
                app.Resources.MergedDictionaries[idx] = _themes;
            else
                app.Resources.MergedDictionaries.Insert(0, _themes);
        }

        if (_palette is not null) app.Resources.MergedDictionaries.Remove(_palette);
        if (_ember is not null) app.Resources.MergedDictionaries.Remove(_ember);
        if (_highContrast is not null) app.Resources.MergedDictionaries.Remove(_highContrast);
        if (_textScale is not null) app.Resources.MergedDictionaries.Remove(_textScale);

        _palette = BuildPaletteDictionary(palette, highContrast);
        app.Resources.MergedDictionaries.Add(_palette);

        _ember = new ResourceDictionary
        {
            Source = new Uri("pack://application:,,,/friday-tray;component/Fluent/Ember.xaml"),
        };
        app.Resources.MergedDictionaries.Add(_ember);

        if (highContrast)
        {
            _highContrast = BuildHighContrastDictionary();
            app.Resources.MergedDictionaries.Add(_highContrast);
        }
        else
        {
            _highContrast = null;
        }

        _textScale = BuildTextScaleDictionary(textScalePercent);
        app.Resources.MergedDictionaries.Add(_textScale);

        if (!highContrast)
            ApplicationAccentColorManager.Apply(ParseColor(palette.Accent), ApplicationTheme.Dark);

        ThemeChanged?.Invoke();
    }

    private static ResourceDictionary BuildPaletteDictionary(PaletteColors palette, bool highContrast)
    {
        var dict = new ResourceDictionary();
        if (highContrast)
        {
            dict["InkColor"] = WpfSystemColors.WindowColor;
            dict["GlassColor"] = WpfSystemColors.WindowColor;
            dict["GlassTopColor"] = WpfSystemColors.WindowColor;
            dict["TextColor"] = WpfSystemColors.WindowTextColor;
            dict["SubtextColor"] = WpfSystemColors.ControlTextColor;
            dict["FaintColor"] = WpfSystemColors.GrayTextColor;
            dict["EmberColor"] = WpfSystemColors.HighlightColor;
            dict["EmberHiColor"] = WpfSystemColors.HighlightColor;
            dict["OnEmberColor"] = WpfSystemColors.HighlightTextColor;
            dict["SignalColor"] = WpfSystemColors.HighlightColor;
            dict["WarnColor"] = WpfSystemColors.HighlightColor;
            dict["ErrorColor"] = WpfSystemColors.HighlightColor;
            dict["EmberWashStartColor"] = WpfColors.Transparent;
            dict["EmberWashEndColor"] = WpfColors.Transparent;
            dict["HairlineTopColor"] = WpfSystemColors.WindowTextColor;
            dict["HairlineBottomColor"] = WpfSystemColors.WindowTextColor;
            dict["WellColor"] = WpfSystemColors.WindowColor;
            dict["CodeWellColor"] = WpfSystemColors.WindowColor;
            dict["SidebarBgColor"] = WpfSystemColors.WindowColor;
            dict["ToastBgColor"] = WpfSystemColors.WindowColor;
            dict["PrimaryBorderColor"] = WpfSystemColors.WindowTextColor;
            dict["PillFillColor"] = WpfSystemColors.WindowColor;
            dict["PillHoverColor"] = WpfSystemColors.WindowColor;
            dict["NavFillColor"] = WpfColors.Transparent;
            dict["NavHoverColor"] = WpfColors.Transparent;
            dict["IconFillColor"] = WpfColors.Transparent;
            dict["IconHoverColor"] = WpfColors.Transparent;
            dict["PillHoverBorderColor"] = WpfSystemColors.HighlightColor;
            dict["NavHoverBorderColor"] = WpfSystemColors.HighlightColor;
            dict["IconHoverBorderColor"] = WpfSystemColors.HighlightColor;
            dict["GlowOpacity"] = 0.0;
            dict["GlowHoverOpacity"] = 0.0;
            return dict;
        }

        var bg = ParseColor(palette.Bg);
        var accent = ParseColor(palette.Accent);

        dict["InkColor"] = bg;
        dict["GlassColor"] = WpfColor.FromArgb(0xD8, bg.R, bg.G, bg.B);
        dict["GlassTopColor"] = WpfColor.FromArgb(0xE6, 0x1C, 0x1F, 0x26);
        dict["TextColor"] = ParseColor(palette.Text);
        dict["SubtextColor"] = ParseColor(palette.Subtext);
        dict["FaintColor"] = ParseColor(palette.Faint);
        dict["EmberColor"] = accent;
        dict["EmberHiColor"] = Lighten(accent, 0.20);
        dict["OnEmberColor"] = WpfColor.FromArgb(0xFF, 0x1D, 0x0F, 0x05);
        dict["SignalColor"] = ParseColor(palette.Signal);
        dict["WarnColor"] = ParseColor(palette.Warn);
        dict["ErrorColor"] = ParseColor(palette.Error);

        var washStart = WpfColor.FromArgb(0x1F, accent.R, accent.G, accent.B);
        var washEnd = WpfColor.FromArgb(0x00, accent.R, accent.G, accent.B);
        dict["EmberWashStartColor"] = washStart;
        dict["EmberWashEndColor"] = washEnd;
        dict["HairlineTopColor"] = WpfColor.FromArgb(0x2E, 0xFF, 0xFF, 0xFF);
        dict["HairlineBottomColor"] = WpfColor.FromArgb(0x0F, 0xFF, 0xFF, 0xFF);
        dict["WellColor"] = WpfColor.FromArgb(0x0D, 0xFF, 0xFF, 0xFF);
        dict["CodeWellColor"] = WpfColor.FromArgb(0x40, 0x00, 0x00, 0x00);
        dict["SidebarBgColor"] = WpfColor.FromArgb(0xB8, 0x0C, 0x0E, 0x12);
        dict["ToastBgColor"] = WpfColor.FromArgb(0xF2, 0x20, 0x23, 0x29);
        dict["PrimaryBorderColor"] = WpfColor.FromArgb(0x40, 0xFF, 0xFF, 0xFF);
        dict["PillFillColor"] = WpfColor.FromArgb(0x14, 0xFF, 0xFF, 0xFF);
        dict["PillHoverColor"] = WpfColor.FromArgb(0x26, 0xFF, 0xFF, 0xFF);
        dict["NavFillColor"] = WpfColor.FromArgb(0x00, 0xFF, 0xFF, 0xFF);
        dict["NavHoverColor"] = WpfColor.FromArgb(0x12, 0xFF, 0xFF, 0xFF);
        dict["IconFillColor"] = WpfColor.FromArgb(0x00, 0xFF, 0xFF, 0xFF);
        dict["IconHoverColor"] = WpfColor.FromArgb(0x22, 0xFF, 0xFF, 0xFF);
        dict["PillHoverBorderColor"] = WpfColor.FromArgb(0x2E, 0xFF, 0xFF, 0xFF);
        dict["NavHoverBorderColor"] = WpfColors.Transparent;
        dict["IconHoverBorderColor"] = WpfColors.Transparent;
        dict["GlowOpacity"] = 0.28;
        dict["GlowHoverOpacity"] = 0.6;

        return dict;
    }

    private static ResourceDictionary BuildHighContrastDictionary()
    {
        var dict = new ResourceDictionary();
        dict["Glass"] = WpfSystemColors.WindowBrush;
        dict["Ink"] = WpfSystemColors.WindowBrush;
        dict["EmberWash"] = WpfBrushes.Transparent;
        dict["Text"] = WpfSystemColors.WindowTextBrush;
        dict["Subtext"] = WpfSystemColors.ControlTextBrush;
        dict["Faint"] = WpfSystemColors.GrayTextBrush;
        dict["Ember"] = WpfSystemColors.HighlightBrush;
        dict["EmberTint"] = WpfBrushes.Transparent;
        dict["Signal"] = WpfSystemColors.HighlightBrush;
        dict["Warn"] = WpfSystemColors.HighlightBrush;
        dict["Error"] = WpfSystemColors.HighlightBrush;
        dict["Hairline"] = WpfSystemColors.WindowTextBrush;
        dict["Well"] = WpfSystemColors.WindowBrush;
        dict["CodeWell"] = WpfSystemColors.WindowBrush;
        dict["EmberFill"] = WpfSystemColors.HighlightBrush;
        dict["OnEmber"] = WpfSystemColors.HighlightTextBrush;
        dict["PrimaryBorder"] = WpfSystemColors.WindowTextBrush;
        dict["SidebarBg"] = WpfSystemColors.WindowBrush;
        dict["ToastBg"] = WpfSystemColors.WindowBrush;
        dict["PillHoverBorder"] = WpfSystemColors.HighlightBrush;
        dict["NavHoverBorder"] = WpfSystemColors.HighlightBrush;
        dict["IconHoverBorder"] = WpfSystemColors.HighlightBrush;
        return dict;
    }

    private static ResourceDictionary BuildTextScaleDictionary(int textScalePercent)
    {
        var dict = new ResourceDictionary();
        dict["FontSizeMicro"] = AppSettings.ScaleFontSize(11.0, textScalePercent);
        dict["FontSizeCaption"] = AppSettings.ScaleFontSize(11.5, textScalePercent);
        dict["FontSizeSmall"] = AppSettings.ScaleFontSize(12.5, textScalePercent);
        dict["FontSizePair"] = AppSettings.ScaleFontSize(13.0, textScalePercent);
        dict["FontSizeNav"] = AppSettings.ScaleFontSize(13.5, textScalePercent);
        dict["FontSizeBody"] = AppSettings.ScaleFontSize(14.0, textScalePercent);
        dict["FontSizeToastIcon"] = AppSettings.ScaleFontSize(15.0, textScalePercent);
        dict["FontSizeIcon"] = AppSettings.ScaleFontSize(16.0, textScalePercent);
        dict["FontSizeHeading"] = AppSettings.ScaleFontSize(26.0, textScalePercent);
        dict["LineHeightSmall"] = AppSettings.ScaleFontSize(18.0, textScalePercent);
        dict["LineHeightBody"] = AppSettings.ScaleFontSize(21.0, textScalePercent);
        return dict;
    }

    private static WpfColor Lighten(WpfColor c, double amount) =>
        WpfColor.FromArgb(
            c.A,
            (byte)Math.Clamp((int)Math.Round(c.R + (255 - c.R) * amount), 0, 255),
            (byte)Math.Clamp((int)Math.Round(c.G + (255 - c.G) * amount), 0, 255),
            (byte)Math.Clamp((int)Math.Round(c.B + (255 - c.B) * amount), 0, 255));

    private static WpfColor ParseColor(string hex)
    {
        hex = hex.TrimStart('#');
        if (hex.Length == 6)
        {
            var r = Convert.ToByte(hex[..2], 16);
            var g = Convert.ToByte(hex[2..4], 16);
            var b = Convert.ToByte(hex[4..6], 16);
            return WpfColor.FromRgb(r, g, b);
        }
        if (hex.Length == 8)
        {
            var a = Convert.ToByte(hex[..2], 16);
            var r = Convert.ToByte(hex[2..4], 16);
            var g = Convert.ToByte(hex[4..6], 16);
            var b = Convert.ToByte(hex[6..8], 16);
            return WpfColor.FromArgb(a, r, g, b);
        }
        return WpfColor.FromRgb(0, 0, 0);
    }

    /// <summary>Shows a modeless window from the WinForms loop, with working keyboard input.</summary>
    public static void Show(Window window)
    {
        System.Windows.Forms.Integration.ElementHost.EnableModelessKeyboardInterop(window);
        window.Show();
    }
}
