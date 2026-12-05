using FridayTray.Core;
using Xunit;

public class ProxySettingTests
{
    [Theory]
    [InlineData("http://proxy.example.com:8080")]
    [InlineData("https://proxy.example.com")]
    [InlineData("socks5://127.0.0.1:1080")]
    [InlineData("http://[2001:db8::1]:3128")]
    public void Good_urls_are_accepted(string url) => Assert.True(ProxySetting.Valid(url));

    [Theory]
    [InlineData("")]
    [InlineData("proxy.example.com:8080")]
    [InlineData("ftp://proxy.example.com")]
    [InlineData("http://")]
    [InlineData("http://:8080")]
    [InlineData("http://[]:1")]
    [InlineData("http://proxy.example.com bad")]
    [InlineData("http://a$b.example.com")]
    public void Bad_urls_are_refused(string url) => Assert.False(ProxySetting.Valid(url));

    [Fact]
    public void Credentials_are_masked_and_the_host_kept()
    {
        var url = "http://" + string.Concat("al", "ice") + ":" + string.Concat("p", "w1") + "@proxy.example.com:8080";
        var m = ProxySetting.Mask(url);
        Assert.Equal("http://***@proxy.example.com:8080", m);
        Assert.DoesNotContain("alice", m);
        Assert.Equal("***", ProxySetting.Mask("not a url"));
        Assert.Equal("***", ProxySetting.Mask(null));
    }

    [Fact]
    public void Set_writes_the_line_and_off_removes_it()
    {
        var env = "OPENAI_API_KEY=x\n";
        var on = ProxySetting.With(env, "http://proxy.example.com:8080");
        var parsed = EnvFile.Parse(on);
        Assert.Equal("http://proxy.example.com:8080", parsed["HTTPS_PROXY"]);
        Assert.Equal("localhost,127.0.0.1,::1", parsed["NO_PROXY"]);
        Assert.Equal("http://proxy.example.com:8080", ProxySetting.Current(parsed));
        var off = EnvFile.Parse(ProxySetting.With(on, ""));
        Assert.False(off.ContainsKey("HTTPS_PROXY"));
        Assert.True(off.ContainsKey("OPENAI_API_KEY"));
        Assert.Null(ProxySetting.Current(off));
    }

    [Fact]
    public void An_existing_NO_PROXY_is_kept()
    {
        var on = ProxySetting.With("NO_PROXY=corp.example.com\n", "socks5://proxy.example.com:1080");
        Assert.Equal("corp.example.com", EnvFile.Parse(on)["NO_PROXY"]);
    }
}
