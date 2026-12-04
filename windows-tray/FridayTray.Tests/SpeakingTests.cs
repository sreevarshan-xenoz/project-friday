using FridayTray.Core;
using Xunit;

public class SpeakingTests : IDisposable
{
    private readonly string _root = Path.Combine(Path.GetTempPath(), "friday-speaking-" + Guid.NewGuid().ToString("N"));
    private readonly Paths _paths;

    public SpeakingTests() => _paths = new Paths(Path.Combine(_root, "local"), Path.Combine(_root, "roaming"));

    public void Dispose()
    {
        if (Directory.Exists(_root))
            Directory.Delete(_root, recursive: true);
    }

    private void InstallVoice()
    {
        var dir = Speaking.VoiceDir(_paths);
        Directory.CreateDirectory(Path.Combine(dir, "bin"));
        Directory.CreateDirectory(Path.Combine(dir, "model"));
        File.WriteAllText(Path.Combine(dir, "bin", "sherpa-onnx-offline-tts.exe"), "");
        File.WriteAllText(Path.Combine(dir, "settings.json"), "{\"kind\": \"kitten\", \"speaker\": 0}");
    }

    [Fact]
    public void A_streaming_answer_sends_only_what_is_new_and_stops_when_rewritten()
    {
        var speech = new StreamedSpeech();
        Assert.Equal("Sure, I", speech.Next("Sure, I"));
        Assert.Equal("", speech.Next("Sure, I"));
        Assert.Equal(" found it.", speech.Next("Sure, I found it."));
        Assert.Equal("  ", speech.Next("Sure, I found it.  "));
        Assert.Equal(" Then more.", speech.Next("Sure, I found it. Then more."));
        Assert.Null(speech.Next("Actually, no."));
        Assert.Null(speech.Next("Sure, I found it. And more."));
    }

    [Fact]
    public void Speaking_as_it_comes_has_a_switch_and_is_on_by_default()
    {
        Assert.Contains(AppSettings.Features, f => f.Name == "speak-as-it-comes");
        Assert.True(AppSettings.FeatureOn(new Dictionary<string, string>(), "speak-as-it-comes"));
    }

    [Fact]
    public void The_voice_names_are_read_from_the_numbered_lines()
    {
        Assert.Equal(["Bella", "Heart", "Voice 3"], Speaking.ParseVoices("0 Bella\r\n1 Heart\n2 Voice 3\n"));
        Assert.Empty(Speaking.ParseVoices("friday-ctl: FRIDAY's voice isn't installed"));
    }

    [Fact]
    public void Nothing_is_spoken_until_the_voice_is_installed_even_if_turned_on()
    {
        Speaking.SetEnabled(_paths, true);
        Assert.False(Speaking.Installed(_paths));
        Assert.False(Speaking.Enabled(_paths));
        InstallVoice();
        Assert.True(Speaking.Enabled(_paths));
        Speaking.SetEnabled(_paths, false);
        Assert.False(Speaking.Enabled(_paths));
    }

    [Fact]
    public void Linnet_is_installed_without_an_external_engine_binary()
    {
        var dir = Speaking.VoiceDir(_paths);
        Directory.CreateDirectory(Path.Combine(dir, "model"));
        Assert.False(Speaking.Installed(_paths));
        File.WriteAllText(Path.Combine(dir, "model", "linnet-en-35m.fp16.safetensors"), "");
        Assert.True(Speaking.Installed(_paths));
    }

    [Fact]
    public void Linnet_is_the_default_engine_when_settings_name_none_and_persisted_engines_stay()
    {
        Assert.Equal("linnet", Speaking.DefaultKind);
        Assert.Equal("linnet", Speaking.Kind(_paths));

        var dir = Speaking.VoiceDir(_paths);
        Directory.CreateDirectory(dir);
        File.WriteAllText(Path.Combine(dir, "settings.json"), "{\"speaker\": 1}");
        Assert.Equal("linnet", Speaking.Kind(_paths));

        File.WriteAllText(Path.Combine(dir, "settings.json"), "{\"kind\": \"\", \"speaker\": 1}");
        Assert.Equal("linnet", Speaking.Kind(_paths));

        File.WriteAllText(Path.Combine(dir, "settings.json"), "{\"kind\": \"kokoro\", \"speaker\": 2}");
        Assert.Equal("kokoro", Speaking.Kind(_paths));
        Speaking.SetSpeaker(_paths, 3);
        Assert.Equal("kokoro", Speaking.Kind(_paths));
    }

    [Fact]
    public void Turning_it_off_when_it_was_never_on_is_fine()
    {
        Speaking.SetEnabled(_paths, false);
        Assert.False(File.Exists(Speaking.FlagFile(_paths)));
    }

    [Fact]
    public void The_chosen_voice_is_kept_and_the_installed_model_is_not_lost()
    {
        InstallVoice();
        Assert.Equal(0, Speaking.Speaker(_paths));
        Speaking.SetSpeaker(_paths, 4);
        Assert.Equal(4, Speaking.Speaker(_paths));
        Assert.Contains("\"kind\":\"kitten\"", File.ReadAllText(Path.Combine(Speaking.VoiceDir(_paths), "settings.json")));
    }

    [Fact]
    public void A_voice_outside_the_range_or_a_broken_settings_file_falls_back_safely()
    {
        InstallVoice();
        Speaking.SetSpeaker(_paths, 99);
        Assert.Equal(Speaking.Voices - 1, Speaking.Speaker(_paths));
        File.WriteAllText(Path.Combine(Speaking.VoiceDir(_paths), "settings.json"), "not json");
        Assert.Equal(0, Speaking.Speaker(_paths));
        Speaking.SetSpeaker(_paths, 2);
        Assert.Equal(2, Speaking.Speaker(_paths));
    }

    [Fact]
    public void The_spoken_length_is_kept_beside_the_voice_and_normal_by_default()
    {
        var root = Path.Combine(Path.GetTempPath(), "friday-length-" + Guid.NewGuid().ToString("N"));
        try
        {
            var paths = new Paths(Path.Combine(root, "cfg"), Path.Combine(root, "state"));
            Assert.Equal("normal", Speaking.Length(paths));
            Speaking.SetSpeaker(paths, 2);
            Speaking.SetLength(paths, "brief");
            Assert.Equal("brief", Speaking.Length(paths));
            Assert.Equal(2, Speaking.Speaker(paths));
        }
        finally { try { Directory.Delete(root, true); } catch (IOException) { } }
    }
}
