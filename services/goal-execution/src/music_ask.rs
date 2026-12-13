//! What people say to control music, as one plain command.
//!
//! The planner routes a goal to `music.control` only when the person's words
//! are exactly one of these, and the music tool (`friday-mobile`) runs the
//! same parse, so what is routed there is what it can do. A longer
//! instruction ("pause the music and open firefox"), a video or a game
//! ("play lofi on youtube") is not parsed and goes the way it always did.

/// Step of "louder" and "turn it down": a tenth of riff's range.
pub const VOLUME_STEP: f64 = 0.1;

/// What the person asked riff to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    /// Search and play (a title, an artist, a mood, a genre).
    Play(String),
    /// One of the choices just offered (1 to 3).
    Pick(usize),
    Resume,
    Pause,
    Stop,
    Next,
    Previous,
    VolumeDelta(f64),
    /// 0.0 to 1.0.
    VolumeLevel(f64),
    Now,
    Queue(String),
}

impl Cmd {
    /// Whether another player can do this when riff can't (a pause or a skip,
    /// not a search for a song).
    pub fn another_player_can(&self) -> bool {
        !matches!(self, Cmd::Play(_) | Cmd::Queue(_) | Cmd::Pick(_))
    }
}

fn norm(text: &str) -> String {
    let mut s = text
        .to_lowercase()
        .replace(['\u{2019}', '\u{2018}'], "'")
        .replace(',', " ");
    s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim_end_matches(['?', '.', '!', ' ']).to_string();
    let mut s = s.as_str();
    'again: loop {
        for p in [
            "hey friday ",
            "friday ",
            "please ",
            "can you ",
            "could you ",
            "would you ",
            "will you ",
        ] {
            if let Some(r) = s.strip_prefix(p) {
                s = r;
                continue 'again;
            }
        }
        break;
    }
    s.strip_suffix(" please").unwrap_or(s).to_string()
}

const NOUNS: [&str; 9] = [
    "music", "song", "track", "tune", "playback", "player", "media", "riff", "it",
];

/// "the music", "this song", "my player", "it".
fn is_noun_phrase(s: &str) -> bool {
    let s = ["the ", "this ", "that ", "my "]
        .iter()
        .find_map(|p| s.strip_prefix(p))
        .unwrap_or(s);
    NOUNS.contains(&s)
}

/// Words that mean the person wants something other than a song.
const NOT_MUSIC: [&str; 12] = [
    "youtube", "video", "videos", "movie", "netflix", "game", "games", "twitch", "chess",
    "episode", "trailer", "spotify",
];

/// The words as a riff command, or `None` when they are not about music or
/// not one plain command (a longer instruction goes to the model instead).
pub fn parse(text: &str) -> Option<Cmd> {
    let s = norm(text);
    let s = s.as_str();
    let one_of = |list: &[&str]| list.contains(&s);

    if one_of(&["pause", "pause it"]) || s.strip_prefix("pause ").is_some_and(is_noun_phrase) {
        return Some(Cmd::Pause);
    }
    if one_of(&[
        "resume",
        "unpause",
        "continue",
        "play",
        "play it",
        "keep playing",
        "resume playing",
    ]) || ["resume ", "play ", "unpause ", "continue "]
        .iter()
        .any(|p| s.strip_prefix(p).is_some_and(is_noun_phrase))
    {
        return Some(Cmd::Resume);
    }
    if s == "stop playing"
        || s.strip_prefix("stop ")
            .is_some_and(|r| r != "it" && is_noun_phrase(r))
    {
        return Some(Cmd::Stop);
    }
    if one_of(&[
        "next",
        "skip",
        "next song",
        "next track",
        "skip it",
        "skip this",
    ]) || s.strip_prefix("skip ").is_some_and(|r| {
        is_noun_phrase(r) || r.strip_prefix("to the next ").is_some_and(is_noun_phrase)
    }) || s.strip_prefix("play the next ").is_some_and(is_noun_phrase)
    {
        return Some(Cmd::Next);
    }
    if one_of(&[
        "previous",
        "prev",
        "previous song",
        "previous track",
        "go back",
        "go back a song",
        "go back a track",
    ]) || s
        .strip_prefix("play the previous ")
        .is_some_and(is_noun_phrase)
    {
        return Some(Cmd::Previous);
    }
    let down = [
        "turn it down",
        "turn it down a bit",
        "quieter",
        "a bit quieter",
        "softer",
        "volume down",
        "lower the volume",
        "lower the music",
        "turn down the volume",
        "turn down the music",
        "turn the music down",
        "turn the volume down",
        "music down",
    ];
    let up = [
        "turn it up",
        "turn it up a bit",
        "louder",
        "a bit louder",
        "volume up",
        "raise the volume",
        "turn up the volume",
        "turn up the music",
        "turn the music up",
        "turn the volume up",
        "music up",
    ];
    if down.contains(&s) {
        return Some(Cmd::VolumeDelta(-VOLUME_STEP));
    }
    if up.contains(&s) {
        return Some(Cmd::VolumeDelta(VOLUME_STEP));
    }
    if let Some(level) = volume_level(s) {
        return Some(Cmd::VolumeLevel(level));
    }
    if one_of(&[
        "what's playing",
        "what is playing",
        "what's playing now",
        "what is playing now",
        "what's playing right now",
        "what is playing right now",
        "what song is this",
        "what song is playing",
        "what track is this",
        "what's this song",
        "what is this song",
        "what am i listening to",
        "now playing",
    ]) {
        return Some(Cmd::Now);
    }
    if let Some(rest) = s.strip_prefix("queue ") {
        let rest = rest.strip_prefix("up ").unwrap_or(rest);
        return query(rest).map(Cmd::Queue);
    }
    if let Some(rest) = s.strip_prefix("add ") {
        let rest = rest
            .strip_suffix(" to the queue")
            .or_else(|| rest.strip_suffix(" to my queue"))
            .or_else(|| rest.strip_suffix(" to queue"));
        return rest.and_then(query).map(Cmd::Queue);
    }
    if let Some(rest) = s.strip_prefix("play ") {
        if let Some(n) = pick_number(rest) {
            return Some(Cmd::Pick(n));
        }
        let rest = rest.strip_prefix("me ").unwrap_or(rest);
        return query(rest).map(Cmd::Play);
    }
    None
}

/// "music volume 30%", "set the music volume to 30 percent" -> 0.3. A plain
/// "volume 30" is the computer's sound, as it always was.
fn volume_level(s: &str) -> Option<f64> {
    let s = s
        .strip_prefix("set ")
        .or(s.strip_prefix("put "))
        .unwrap_or(s);
    let s = s.strip_prefix("the ").unwrap_or(s);
    let s = ["music ", "riff's ", "riff "]
        .iter()
        .find_map(|p| s.strip_prefix(p))?;
    let s = s.strip_prefix("volume")?.trim_start();
    let s = s.strip_prefix("to ").or(s.strip_prefix("at ")).unwrap_or(s);
    let n = s
        .strip_suffix(" percent")
        .or(s.strip_suffix('%'))
        .unwrap_or(s)
        .trim();
    let n: f64 = n.parse().ok().filter(|n: &f64| (0.0..=100.0).contains(n))?;
    Some(n / 100.0)
}

/// "1", "number 2", "option 3", "the first one" -> 1 to 3.
fn pick_number(s: &str) -> Option<usize> {
    let s = s.strip_suffix(" one").unwrap_or(s);
    let s = ["number ", "option ", "choice ", "the "]
        .iter()
        .find_map(|p| s.strip_prefix(p))
        .unwrap_or(s);
    match s {
        "1" | "first" | "one" => Some(1),
        "2" | "second" | "two" => Some(2),
        "3" | "third" | "three" => Some(3),
        _ => None,
    }
}

/// The words to search for, unless the ask is about something other than music.
fn query(rest: &str) -> Option<String> {
    let rest = rest.trim();
    let blocked = rest
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| NOT_MUSIC.contains(&w));
    (!rest.is_empty() && !blocked && rest.len() <= 200).then(|| rest.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_people_say_becomes_a_riff_command() {
        use Cmd::*;
        let table: &[(&str, Option<Cmd>)] = &[
            ("pause", Some(Pause)),
            ("Pause the music.", Some(Pause)),
            ("please pause the song", Some(Pause)),
            ("friday, pause it", Some(Pause)),
            ("resume", Some(Resume)),
            ("play", Some(Resume)),
            ("play the music", Some(Resume)),
            ("stop the music", Some(Stop)),
            ("stop", None),
            ("stop it", None),
            ("next", Some(Next)),
            ("skip this song", Some(Next)),
            ("skip to the next track", Some(Next)),
            ("previous", Some(Previous)),
            ("go back a song", Some(Previous)),
            ("turn it down", Some(VolumeDelta(-0.1))),
            ("Turn the music down", Some(VolumeDelta(-0.1))),
            ("louder", Some(VolumeDelta(0.1))),
            ("volume up", Some(VolumeDelta(0.1))),
            ("music volume 30%", Some(VolumeLevel(0.3))),
            ("volume 30%", None),
            ("set the volume to 30", None),
            (
                "set the music volume to 45 percent",
                Some(VolumeLevel(0.45)),
            ),
            ("music volume 150", None),
            ("what's playing?", Some(Now)),
            ("what song is this", Some(Now)),
            ("play something calm", Some(Play("something calm".into()))),
            ("play some jazz", Some(Play("some jazz".into()))),
            (
                "play me songs by Adele",
                Some(Play("songs by adele".into())),
            ),
            ("play 1", Some(Pick(1))),
            ("play the second one", Some(Pick(2))),
            ("queue blue in green", Some(Queue("blue in green".into()))),
            (
                "add hello by adele to the queue",
                Some(Queue("hello by adele".into())),
            ),
            // Not music, or not one plain command.
            ("play lofi on youtube", None),
            ("play chess with me", None),
            ("play a video about rust", None),
            ("pause the download", None),
            ("what's the time", None),
            ("pause the music and turn the volume down", None),
            ("play", Some(Resume)),
        ];
        for (said, want) in table {
            assert_eq!(&parse(said), want, "{said:?}");
        }
    }
}
