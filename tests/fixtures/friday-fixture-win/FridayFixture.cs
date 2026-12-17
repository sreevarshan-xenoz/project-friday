// FRIDAY Fixture (Windows): a tiny WinForms window with fixed, documented
// controls, so the real UI Automation path has a repeatable test. The same
// controls as the GTK fixture (tests/fixtures/README.md says what each is for).
//
// Every button click appends one line ("click <id>") to the file named by
// FIXTURE_LOG and puts "last: <id>" in the label. Once, when the window is
// shown, it appends one "geometry {...}" line: each control's place on the
// screen in pixels (x, y, width, height), the ground truth a test compares UI
// Automation to. No network, no other files.
//
// Written in C# 5 so the inbox compiler builds it with no SDK:
//   C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe /target:winexe /out:FridayFixture.exe
//     /r:System.Windows.Forms.dll /r:System.Drawing.dll FridayFixture.cs
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;

static class Program
{
    [DllImport("user32.dll")]
    static extern bool SetProcessDPIAware();

    [STAThread]
    static void Main()
    {
        // Places are physical pixels, like the host's.
        try { SetProcessDPIAware(); } catch (EntryPointNotFoundException) { }
        Application.EnableVisualStyles();
        Application.Run(new FixtureForm());
    }
}

class FixtureForm : Form
{
    const string Title = "FRIDAY Fixture";
    const string Renamed = "FRIDAY Fixture (renamed)";
    readonly string logPath = Environment.GetEnvironmentVariable("FIXTURE_LOG");
    readonly Label last = new Label();
    readonly Dictionary<string, Control> named = new Dictionary<string, Control>();

    public FixtureForm()
    {
        Text = Title;
        StartPosition = FormStartPosition.Manual;
        Location = new Point(100, 80);
        ClientSize = new Size(560, 420);

        Add(new Button(), "Save", "save", 12, 12, 100, 30);
        Add(new Button(), "Open", "open", 120, 12, 100, 30);
        Add(new Button(), "Export as PDF", "export", 228, 12, 120, 30);
        Add(new Button(), "Send", "send", 356, 12, 100, 30);

        Button off = Add(new Button(), "Disabled action", "disabled", 12, 52, 140, 30);
        off.Enabled = false;
        // An icon-sized button with no text: no name.
        Add(new Button(), "", "nameless", 160, 52, 30, 30);
        // A button named like a card field: listed, but never matched by the fast path.
        Add(new Button(), "Credit card number", "card", 200, 52, 150, 30);

        GroupBox left = new GroupBox { Text = "Left panel", Location = new Point(12, 92), Size = new Size(160, 60) };
        GroupBox right = new GroupBox { Text = "Right panel", Location = new Point(190, 92), Size = new Size(160, 60) };
        Controls.Add(left);
        Controls.Add(right);
        Add(new Button(), "Apply", "apply-left", 10, 20, 100, 30, left);
        Add(new Button(), "Apply", "apply-right", 10, 20, 100, 30, right);

        CheckBox dark = new CheckBox { Text = "Dark mode", Location = new Point(12, 164), Size = new Size(140, 24) };
        dark.CheckedChanged += delegate { Note("dark-mode"); };
        Controls.Add(dark);
        named["dark-mode"] = dark;

        TextBox search = new TextBox { Location = new Point(12, 200), Size = new Size(300, 24), AccessibleName = "Search" };
        Controls.Add(search);
        named["search"] = search;
        TextBox secret = new TextBox { Location = new Point(12, 232), Size = new Size(300, 24), UseSystemPasswordChar = true, AccessibleName = "Master passphrase" };
        Controls.Add(secret);
        named["master-passphrase"] = secret;

        last.Text = "last: none";
        last.Location = new Point(12, 268);
        last.Size = new Size(300, 24);
        Controls.Add(last);

        Button show = Add(new Button(), "Show dialog", "show-dialog", 12, 304, 120, 30);
        Button retitle = Add(new Button(), "Change title", "change-title", 140, 304, 120, 30);
        show.Click += delegate { ShowDialogBox(); };
        retitle.Click += delegate { Text = Renamed; };

        Shown += delegate { WriteLayout(); };
    }

    Button Add(Button b, string text, string id, int x, int y, int w, int h)
    {
        return Add(b, text, id, x, y, w, h, this);
    }

    Button Add(Button b, string text, string id, int x, int y, int w, int h, Control parent)
    {
        b.Text = text;
        b.Location = new Point(x, y);
        b.Size = new Size(w, h);
        b.Click += delegate { Note(id); };
        parent.Controls.Add(b);
        named[id] = b;
        return b;
    }

    void Note(string id)
    {
        last.Text = "last: " + id;
        Append("click " + id);
    }

    void Append(string line)
    {
        if (!string.IsNullOrEmpty(logPath)) File.AppendAllText(logPath, line + "\n");
    }

    void ShowDialogBox()
    {
        using (Form dlg = new Form())
        {
            dlg.Text = "FRIDAY Fixture dialog";
            dlg.StartPosition = FormStartPosition.CenterParent;
            dlg.ClientSize = new Size(260, 70);
            dlg.FormBorderStyle = FormBorderStyle.FixedDialog;
            dlg.MinimizeBox = false;
            dlg.MaximizeBox = false;
            string[][] buttons = { new[] { "OK", "ok" }, new[] { "Cancel", "cancel" } };
            for (int i = 0; i < buttons.Length; i++)
            {
                string text = buttons[i][0], id = buttons[i][1];
                Button b = new Button { Text = text, Location = new Point(12 + i * 110, 20), Size = new Size(100, 30) };
                b.Click += delegate { Note(id); dlg.Close(); };
                dlg.Controls.Add(b);
            }
            dlg.ShowDialog(this);
        }
    }

    void WriteLayout()
    {
        StringBuilder json = new StringBuilder("{");
        bool first = true;
        foreach (KeyValuePair<string, Control> kv in named)
        {
            Rectangle r = kv.Value.RectangleToScreen(kv.Value.ClientRectangle);
            if (!first) json.Append(",");
            first = false;
            json.Append(string.Format(CultureInfo.InvariantCulture, "\"{0}\":[{1},{2},{3},{4}]", kv.Key, r.X, r.Y, r.Width, r.Height));
        }
        json.Append("}");
        Append("geometry " + json);
    }
}
