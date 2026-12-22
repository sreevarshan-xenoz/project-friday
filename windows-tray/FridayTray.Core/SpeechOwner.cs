namespace FridayTray.Core;

/// <summary>
/// Who is being read aloud now (an answer card, as an opaque owner). A card that is replaced, closed or
/// ends stops speech only if it is the one speaking: <see cref="Stop"/> is a no-op for anyone else, so a
/// replaced ask or a closed local answer cannot cut off a newer ask's voice. The person's own stop, panic
/// and the talk key stop everything: <see cref="StopAll"/>.
/// </summary>
public sealed class SpeechOwner
{
    private readonly object _lock = new();
    private object? _owner;

    public object? Current { get { lock (_lock) return _owner; } }

    /// <summary>This owner is the one speaking now (whoever was before is no longer).</summary>
    public void Start(object owner)
    {
        lock (_lock)
            _owner = owner;
    }

    /// <summary>True when <paramref name="owner"/> was the speaker and so speech should be stopped.</summary>
    public bool Stop(object owner)
    {
        lock (_lock)
        {
            if (!ReferenceEquals(_owner, owner))
                return false;
            _owner = null;
            return true;
        }
    }

    public void StopAll()
    {
        lock (_lock)
            _owner = null;
    }
}
