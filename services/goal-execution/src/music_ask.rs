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
    /// What is queued after this song.
    QueueList,
    /// Take a song out of the queue: the one that matches these words, or
    /// (`None`) the next one.
    QueueRemove(Option<String>),
    /// Move the song that matches these words to the front of the queue.
    QueueMoveTop(String),
    /// Search for a song and put it first in the queue.
    QueueNext(String),
    /// One of the choices just offered (1 to 3), put first in the queue.
    PickNext(usize),
    /// Empty the queue.
    QueueClear,
    /// Start the queued song that matches these words now.
    SkipTo(String),
}

impl Cmd {
    /// Whether another player can do this when riff can't (a pause or a skip,
    /// not a search for a song or anything about riff's queue).
    pub fn another_player_can(&self) -> bool {
        !matches!(
            self,
            Cmd::Play(_)
                | Cmd::Queue(_)
                | Cmd::Pick(_)
                | Cmd::QueueList
                | Cmd::QueueRemove(_)
                | Cmd::QueueMoveTop(_)
                | Cmd::QueueNext(_)
                | Cmd::PickNext(_)
                | Cmd::QueueClear
                | Cmd::SkipTo(_)
        )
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

/// Whether the sentence, a greeting off the front and a closing `?.!` off the
/// back, is plain words and nothing else: letters, digits, single spaces,
/// apostrophes and hyphens. Any other mark (`.` `,` `;` `:` `&` `+` `/`, a
/// line break, a look-alike such as `，` or U+2028) could join a second
/// instruction, so such a sentence is not taken as one music command.
fn plain_sentence(text: &str) -> bool {
    let mut t = text.trim().to_lowercase();
    'again: loop {
        for greeting in ["hey friday", "friday", "please"] {
            if let Some(rest) = t.strip_prefix(greeting) {
                t = rest.trim_start_matches([',', ' ']).to_string();
                continue 'again;
            }
        }
        break;
    }
    t.trim_end_matches(['?', '.', '!', ' '])
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '\'' | '\u{2018}' | '\u{2019}' | '-'))
}

/// The words as a riff command, or `None` when they are not about music or
/// not one plain command (a longer instruction goes to the model instead).
/// Only a sentence that is plain words and one command counts (an allow-list:
/// see `plain_sentence` and `query`); anything else goes to the model, which is
/// also where a title with "and" in it ("Rock and Roll") goes: the safe cost.
/// A second instruction written as plain words in another language cannot be
/// told from a title: it is searched as one, and never carried out.
pub fn parse(text: &str) -> Option<Cmd> {
    let s = norm(text);
    let names_a_song = ["play ", "queue ", "add ", "skip to ", "remove ", "move "]
        .iter()
        .any(|p| s.starts_with(p));
    if names_a_song && !plain_sentence(text) {
        return None;
    }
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
    if let Some(cmd) = queue_edit(s) {
        return Some(cmd);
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
        if let Some(r) = rest.strip_suffix(" next") {
            // "play 1 next" is a choice just offered; "play <title> next" a
            // search. "this", "it" and the like name nothing to look for.
            if let Some(n) = pick_number(r) {
                return Some(Cmd::PickNext(n));
            }
            let r = r.strip_prefix("me ").unwrap_or(r);
            return named(r).map(Cmd::QueueNext);
        }
        let rest = rest.strip_prefix("me ").unwrap_or(rest);
        return query(rest).map(Cmd::Play);
    }
    None
}

/// "the next song" and the like, which name a place in the queue, not a song.
fn is_next_song(s: &str) -> bool {
    s.strip_prefix("the next ")
        .or_else(|| s.strip_prefix("next "))
        .is_some_and(|r| matches!(r, "song" | "track" | "one" | "tune"))
}

/// The title or artist words a queue ask names: a plain `query`, but never
/// "it", "this song" or "the next one", which name nothing to look for.
fn named(rest: &str) -> Option<String> {
    let rest = rest.trim();
    let pronoun = matches!(rest, "this" | "that" | "these" | "those" | "them" | "one");
    (!pronoun && !is_noun_phrase(rest) && !is_next_song(rest))
        .then(|| query(rest))
        .flatten()
}

/// Words that mean "go to that part of the song", not "go to that song".
const SEEK_WORDS: [&str; 18] = [
    "end",
    "start",
    "beginning",
    "chorus",
    "verse",
    "bridge",
    "intro",
    "outro",
    "middle",
    "part",
    "chapter",
    "minute",
    "minutes",
    "second",
    "seconds",
    "hour",
    "timestamp",
    "drop",
];

/// "skip to <title>": a title, not a time ("skip to 2:30") or a part of the
/// song ("skip to the chorus").
fn skip_target(rest: &str) -> Option<String> {
    let rest = rest.strip_suffix(" in the queue").unwrap_or(rest);
    let seeks = rest
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| SEEK_WORDS.contains(&w));
    let timed = rest.chars().any(|c| c == ':')
        && rest
            .chars()
            .all(|c| c.is_ascii_digit() || c == ':' || c == ' ');
    (!seeks && !timed).then(|| named(rest)).flatten()
}

/// What people say to look at or change riff's queue. Strict on purpose: a
/// wrong guess here changes someone's queue, so each form needs its own
/// words ("from the queue", "to the top of the queue") and a title is never
/// "it" or "this". The words after the verb are matched against the queue
/// itself, and only one match is acted on.
fn queue_edit(s: &str) -> Option<Cmd> {
    let one_of = |list: &[&str]| list.contains(&s);
    if one_of(&[
        "what's next in the queue",
        "what is next in the queue",
        "what's next in my queue",
        "what is next in my queue",
        "what's in the queue",
        "what is in the queue",
        "what's in my queue",
        "what is in my queue",
        "what's queued",
        "what is queued",
        "what's up next in the queue",
        "what song is next",
        "what track is next",
        "what's the next song",
        "what is the next song",
        "what's the next track",
        "what is the next track",
        "show the queue",
        "show me the queue",
        "show my queue",
        "list the queue",
        "list my queue",
    ]) {
        return Some(Cmd::QueueList);
    }
    if one_of(&[
        "clear the queue",
        "clear my queue",
        "clear queue",
        "empty the queue",
        "empty my queue",
    ]) {
        return Some(Cmd::QueueClear);
    }
    if one_of(&["remove the next song", "remove the next track"]) {
        return Some(Cmd::QueueRemove(None));
    }
    if let Some(rest) = s.strip_prefix("remove ") {
        let rest = ["from the queue", "from my queue", "from queue"]
            .iter()
            .find_map(|suffix| rest.strip_suffix(suffix))?
            .trim_end();
        if is_next_song(rest) {
            return Some(Cmd::QueueRemove(None));
        }
        return named(rest).map(|t| Cmd::QueueRemove(Some(t)));
    }
    if let Some(rest) = s.strip_prefix("move ") {
        let rest = ["of the queue", "of my queue"]
            .iter()
            .find_map(|suffix| rest.strip_suffix(suffix))?
            .trim_end();
        let rest = ["to the top", "to the front"]
            .iter()
            .find_map(|suffix| rest.strip_suffix(suffix))?
            .trim_end();
        return named(rest).map(Cmd::QueueMoveTop);
    }
    if let Some(rest) = s.strip_prefix("skip to ") {
        // "skip to the next song" is the plain Next, matched before this.
        return skip_target(rest).map(Cmd::SkipTo);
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

/// Words that join a second instruction to the first, or name another action
/// or the app to play in. Any of them in the words after "play" means it is
/// not one plain music command.
const NOT_ONE_COMMAND: &[&str] = &[
    "and",
    "then",
    "also",
    "after",
    "before",
    "while",
    "plus",
    "with",
    "using",
    "via",
    "open",
    "launch",
    "install",
    "uninstall",
    "update",
    "upgrade",
    "buy",
    "order",
    "pay",
    "transfer",
    "email",
    "mail",
    "send",
    "delete",
    "remove",
    "erase",
    "format",
    "rm",
    "search",
    "check",
    "download",
    "run",
    "call",
    "text",
    "message",
    "post",
    "close",
    "quit",
    "kill",
    "shut",
    "shutdown",
    "reboot",
    "restart",
    "sudo",
    "vlc",
    "mpv",
    "firefox",
    "chrome",
    "chromium",
    "brave",
    "kodi",
];

/// Most words a title or artist may have for the no-model route.
const MAX_WORDS: usize = 8;

/// The words to search for, unless the ask is about something other than music
/// or is more than one plain command: at most [`MAX_WORDS`] words, none from the
/// deny lists, and "please", "now" or "thanks" only at the very start or end.
fn query(rest: &str) -> Option<String> {
    let rest = rest.trim();
    let words: Vec<&str> = rest.split_whitespace().collect();
    let polite_inside = words
        .iter()
        .enumerate()
        .any(|(i, w)| matches!(*w, "please" | "now" | "thanks") && i != 0 && i + 1 != words.len());
    let blocked = rest
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| NOT_MUSIC.contains(&w) || NOT_ONE_COMMAND.contains(&w));
    (!rest.is_empty()
        && !blocked
        && !polite_inside
        && words.len() <= MAX_WORDS
        && rest.len() <= 200)
        .then(|| rest.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_sentence_that_is_one_music_command_is_taken() {
        // A second clause, another action or an app to play in: the model's
        // path, with whatever asks first on it (a title with "and" goes there too).
        for ask in [
            "play the song and install firefox",
            "play jazz and email Bob",
            "play something and buy tickets",
            "play the music and open firefox",
            "play something calm and check the weather",
            "play audio.mp3 in vlc",
            "play jazz, then pause",
            "play jazz; delete the folder",
            "play jazz & open firefox",
            "queue Blue in Green and send a mail",
            "skip to So What and then quit",
            "play something with vlc",
            "play Rock and Roll",
            // Any mark that could join a second instruction, a look-alike
            // separator, a line break, "please" in the middle, a long argument.
            "play jazz. rm notes.txt",
            "play jazz. update system",
            "play jazz. pay bob",
            "play jazz: close discord",
            "play jazz+quit",
            "play jazz/quit",
            "play something calm please shut down",
            "play something now and then",
            "play jazz\u{ff0c}close discord",
            "play jazz\u{ff1b}close discord",
            "play jazz\u{ff06}close discord",
            "play jazz\u{2028}quit",
            "play jazz\rquit",
            "play jazz\nquit",
            "play one two three four five six seven eight nine",
        ] {
            assert_eq!(parse(ask), None, "{ask}");
        }
        // One command is still one command, a greeting's comma included.
        assert_eq!(
            parse("hey friday, play something calm"),
            Some(Cmd::Play("something calm".into()))
        );
        assert_eq!(
            parse("queue Blue in Green"),
            Some(Cmd::Queue("blue in green".into()))
        );
        for (ask, want) in [
            ("play Blue in Green", "blue in green"),
            ("play Don't Stop Believin'", "don't stop believin'"),
            (
                "play Don\u{2019}t Stop Believin\u{2019}",
                "don't stop believin'",
            ),
            ("play rock-n-roll", "rock-n-roll"),
            ("play something calm?", "something calm"),
        ] {
            assert_eq!(parse(ask), Some(Cmd::Play(want.into())), "{ask}");
        }
        // A second instruction in another language, written as plain words,
        // cannot be told from a title: it is searched as one and never carried out.
        assert_eq!(
            parse("play jazz et ferme la fen\u{ea}tre"),
            Some(Cmd::Play("jazz et ferme la fen\u{ea}tre".into()))
        );
        assert_eq!(parse("pause, please"), Some(Cmd::Pause));
        assert_eq!(parse("next"), Some(Cmd::Next));
        assert_eq!(parse("what's playing"), Some(Cmd::Now));
    }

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
            // The queue: look, take out, move up, put next, clear, skip to.
            ("what's next in the queue?", Some(QueueList)),
            ("show me the queue", Some(QueueList)),
            ("what song is next", Some(QueueList)),
            ("remove the next song", Some(QueueRemove(None))),
            (
                "remove the next song from the queue",
                Some(QueueRemove(None)),
            ),
            (
                "Remove Blue in Green from the queue.",
                Some(QueueRemove(Some("blue in green".into()))),
            ),
            (
                "move so what to the top of the queue",
                Some(QueueMoveTop("so what".into())),
            ),
            (
                "move so what to the front of my queue",
                Some(QueueMoveTop("so what".into())),
            ),
            ("clear the queue", Some(QueueClear)),
            ("please empty my queue", Some(QueueClear)),
            (
                "play hello by adele next",
                Some(QueueNext("hello by adele".into())),
            ),
            (
                "play me something calm next",
                Some(QueueNext("something calm".into())),
            ),
            ("play 2 next", Some(PickNext(2))),
            ("play the first one next", Some(PickNext(1))),
            ("skip to so what", Some(SkipTo("so what".into()))),
            (
                "skip to so what in the queue",
                Some(SkipTo("so what".into())),
            ),
            // A false positive here changes a queue: these are all misses.
            ("what's next", None),
            ("what's next on my calendar", None),
            ("clear the queue and the cache", None),
            ("clear my downloads", None),
            ("clear", None),
            ("remove it from the queue", None),
            ("remove this song from the queue", None),
            ("remove the song", None),
            ("remove firefox from the dock", None),
            ("remove blue in green", None),
            ("remove from the queue", None),
            ("move firefox to the top", None),
            ("move the window to the top of the screen", None),
            ("move so what to the top", None),
            ("play this next", None),
            ("play it next", None),
            ("play that song next", None),
            ("play lofi on youtube next", None),
            ("skip to the chorus", None),
            ("skip to the end", None),
            ("skip to 2:30", None),
            ("skip to minute 3", None),
            ("skip to it", None),
            ("skip to the next song", Some(Next)),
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
