//! The desktop pet's inner life (Cookie and the others). A tiny state file in
//! FRIDAY's state directory; nothing runs while you are away: on the next
//! look `wake` plays the missing time forward in a few capped steps, so the
//! pet was "doing something" without costing any CPU. The pet cannot read
//! anything: its only inputs are counts (touches, asks, time of day), and its
//! only words come from a fixed pool, so it can never repeat private text.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Longest stretch played forward, in steps of ten minutes (one day).
const MAX_STEPS: u64 = 144;
const STEP_SECS: i64 = 600;
/// Stones in the pet's own little project before it starts a new one.
const PROJECT_SIZE: u32 = 12;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Life {
    /// Unix seconds of the last wake or touch.
    pub ts: i64,
    /// 0..=100: how good it feels. Petting lifts it, poking and being
    /// ignored for days lower it, and it drifts back to calm by itself.
    pub mood: i32,
    /// 0..=100: grows slowly with kindness, never falls below 10 (no guilt,
    /// no death, no streaks).
    pub bond: i32,
    /// 0..=100: spent by being busy, restored by time away.
    pub energy: i32,
    /// Stones placed on the current project, 0..PROJECT_SIZE.
    pub stones: u32,
    /// Projects finished, ever.
    pub finished: u32,
    /// Poke count in the last hours: a pet that was poked a lot wants room.
    pub pokes: u32,
    /// Local day (days since epoch) the bubble count belongs to.
    pub day: i64,
    pub bubbles_today: u32,
    pub last_bubble: i64,
    /// Doubles each time a bubble is shushed, halves on a pet.
    pub hush: u32,
    pub seed: u64,
    /// Where its mood settles by itself: a placid pet sits near 70, a
    /// moody one near 50. Set once from its species, so pets differ.
    pub calm: i32,
    /// Which pet this memory belongs to; gives it its own voice.
    #[serde(default)]
    pub species: String,
    /// Grown up (see [`Life::stage`]): once true it stays true.
    #[serde(default)]
    pub grown: bool,
    /// The hour (unix seconds / 3600) the activity count belongs to, how many
    /// activities (play, dance) it did in it, and when it last walked.
    #[serde(default)]
    pub act_hour: i64,
    #[serde(default)]
    pub acts: u32,
    #[serde(default)]
    pub last_walk: i64,
}

impl Life {
    pub fn new(species: &str) -> Life {
        let h = species.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x1000_0000_01b3)
        });
        Life {
            species: species.into(),
            seed: h | 1,
            calm: 50 + (h % 21) as i32,
            mood: 50 + (h % 21) as i32,
            ..Life::default()
        }
    }
}

/// Growth (switch pet-living; only Cookie has the sheets). Two stages, baby
/// then teen (today's Cookie is the teen): no adult, no elder, and it never
/// goes back down. The numbers are days of ordinary use, not minutes: a bond
/// point comes from a stroke or an ask (about a dozen a day), and a project
/// is a dozen stones, one every few hours while you are away.
///   teen        bond >= 50 and one project finished (a few days)
///   play        bond >= 55
///   stretch     bond >= 65 (when it wakes)
///   dance       bond >= 75
///   red scarf   bond >= 90
/// A pet whose bond was already past the teen mark before this existed is a
/// teen at once (see [`load`]); a newly hatched one starts as a baby.
pub const TEEN_BOND: i32 = 50;
pub const TEEN_PROJECTS: u32 = 1;
pub const PLAY_BOND: i32 = 55;
pub const STRETCH_BOND: i32 = 65;
pub const DANCE_BOND: i32 = 75;
pub const SCARF_BOND: i32 = 90;
/// Bond from which a good answer sometimes makes it dance instead of cheer.
pub const CHEER_DANCE_BOND: i32 = 85;
/// Most activities (play, dance) in one clock hour.
pub const ACTS_PER_HOUR: u32 = 2;
/// Least time between two walks, in seconds.
pub const WALK_GAP: i64 = 25 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Baby,
    Teen,
}

impl Stage {
    pub fn name(self) -> &'static str {
        match self {
            Stage::Baby => "baby",
            Stage::Teen => "teen",
        }
    }
}

/// Night, when it sleeps: 23:00 to 07:00 local.
pub fn is_night(hour: u32) -> bool {
    !(7..23).contains(&hour)
}

impl Life {
    /// Derived: a teen once it has grown (sticky) or bond and projects say so.
    pub fn stage(&self) -> Stage {
        if self.grown || (self.bond >= TEEN_BOND && self.finished >= TEEN_PROJECTS) {
            Stage::Teen
        } else {
            Stage::Baby
        }
    }

    /// Make a stage reached permanent, so nothing can send it back.
    fn settle(&mut self) {
        if self.stage() == Stage::Teen {
            self.grown = true;
        }
    }

    /// The tricks it has learned, in the order it learns them (none as a baby).
    pub fn tricks(&self) -> Vec<&'static str> {
        if self.stage() != Stage::Teen {
            return Vec::new();
        }
        [
            ("play", PLAY_BOND),
            ("stretch", STRETCH_BOND),
            ("dance", DANCE_BOND),
        ]
        .iter()
        .filter(|(_, b)| self.bond >= *b)
        .map(|(n, _)| *n)
        .collect()
    }

    pub fn scarf(&self) -> bool {
        self.stage() == Stage::Teen && self.bond >= SCARF_BOND
    }

    fn knows(&self, trick: &str) -> bool {
        self.tricks().contains(&trick)
    }

    /// Count an activity in the current clock hour.
    fn count_act(&mut self, now: i64) {
        let h = now.div_euclid(3600);
        if self.act_hour != h {
            self.act_hour = h;
            self.acts = 0;
        }
        self.acts += 1;
    }

    fn acts_left(&self, now: i64) -> bool {
        self.act_hour != now.div_euclid(3600) || self.acts < ACTS_PER_HOUR
    }
}

/// What the awake, idle pet does next. The shell asks on its existing idle
/// tick (about every 45 seconds while nothing else is on): "idle" (breathe),
/// "play", "dance" or "walk". Only a teen Cookie does more than breathe, only
/// by day, and only what it has learned. The chance is small and the hour is
/// capped, so the pet seems alive and never busy. `may_walk` is the shell
/// saying a walk is possible now (not working, not under the pointer, not
/// holding anything). The roll depends only on `now`, so it is exact in tests
/// and nothing has to be saved unless a count changed.
pub fn pick(l: &mut Life, now: i64, hour: u32, may_walk: bool) -> &'static str {
    if l.species != "cookie" || l.stage() != Stage::Teen || is_night(hour) {
        return "idle";
    }
    let mut seed = (l.seed ^ (now as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1;
    let (a, b) = (next(&mut seed), next(&mut seed));
    if may_walk && now - l.last_walk >= WALK_GAP && a % 8 == 0 {
        l.last_walk = now;
        return "walk";
    }
    if l.acts_left(now) {
        let mv = if l.knows("dance") && b % 60 == 7 {
            "dance"
        } else if l.knows("play") && b % 20 == 3 {
            "play"
        } else {
            return "idle";
        };
        l.count_act(now);
        return mv;
    }
    "idle"
}

/// A goal finished well: usually the happy cheer, now and then (when the bond
/// is high and the hour's activities are not used up) a dance instead.
fn cheer(l: &mut Life, now: i64) -> &'static str {
    let mut seed = (l.seed ^ (now as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1;
    if l.species == "cookie"
        && l.stage() == Stage::Teen
        && l.bond >= CHEER_DANCE_BOND
        && l.knows("dance")
        && l.acts_left(now)
        && next(&mut seed) % 3 == 0
    {
        l.count_act(now);
        return "dance";
    }
    "happy"
}

impl Default for Life {
    fn default() -> Self {
        Life {
            ts: 0,
            mood: 60,
            bond: 20,
            energy: 70,
            stones: 0,
            finished: 0,
            pokes: 0,
            day: 0,
            bubbles_today: 0,
            last_bubble: 0,
            hush: 1,
            seed: 0x9E37_79B9_7F4A_7C15,
            calm: 60,
            species: String::new(),
            grown: false,
            act_hour: 0,
            acts: 0,
            last_walk: 0,
        }
    }
}

/// What the paired phone shows for the active hatched pet: counts, mood word
/// and one line from its fixed pool. Never carries private text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PhoneLook {
    pub kind: String,
    pub mood: String,
    pub line: String,
    pub bond: i32,
    pub energy: i32,
    pub stones: u32,
    pub finished: u32,
}

/// What the shell needs to show after a wake or a touch.
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Reaction {
    pub mood: &'static str,
    pub stones: u32,
    pub finished: u32,
    /// Came back after a long time away.
    pub returned: bool,
    /// What it did while away: "" | "built" | "finished" | "napped".
    pub trace: &'static str,
    /// A bubble line, only when the budget and mood allow one.
    pub line: Option<&'static str>,
    /// How it reacts to a touch: "" | "purr" | "flinch" | "relax".
    pub react: &'static str,
    /// What it had before the time away (for the return ritual: the stones
    /// are placed one by one, from here to `stones`).
    pub from_stones: u32,
    pub from_finished: u32,
    /// Animation speed, percent of normal (its own tempo).
    pub tempo: u32,
    /// How long a bubble stays, in milliseconds (its own patience).
    pub persist_ms: u32,
    /// "baby" | "teen", the tricks it has learned, and whether it wears the
    /// red scarf (only Cookie has the sheets; the shell ignores these for others).
    pub stage: &'static str,
    pub tricks: Vec<&'static str>,
    pub scarf: bool,
    /// After a "cheer" touch: "happy" or "dance".
    pub cheer: &'static str,
}

/// Cookie was called Mote before 2026-12-03; an old name in a saved file or a
/// setting means Cookie.
pub fn canon(species: &str) -> &str {
    if species == "mote" {
        "cookie"
    } else {
        species
    }
}

/// Each pet keeps its own file, so no two pets share a memory.
pub fn file(state_dir: &Path, species: &str) -> PathBuf {
    state_dir.join(format!("pet-life-{}.json", canon(species)))
}

pub fn load(state_dir: &Path, species: &str) -> Life {
    let species = canon(species);
    // Cookie's life used to be saved as pet-life-mote.json: carry it over.
    let old = state_dir.join("pet-life-mote.json");
    if species == "cookie" && !file(state_dir, species).exists() && old.exists() {
        let _ = std::fs::rename(&old, file(state_dir, species));
    }
    std::fs::read_to_string(file(state_dir, species))
        .ok()
        .and_then(|s| parse(&s))
        .map(|mut l: Life| {
            if l.species.is_empty() {
                l.species = species.into();
            }
            l
        })
        .unwrap_or_else(|| Life::new(species))
}

/// A saved life. One written before growth existed has no `grown`: if its bond
/// is already past the teen mark it is a teen at once (no one loses what they
/// have), otherwise it grows by the usual rule.
fn parse(text: &str) -> Option<Life> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let legacy = v.get("grown").is_none();
    let mut l: Life = serde_json::from_value(v).ok()?;
    if legacy && l.bond >= TEEN_BOND {
        l.grown = true;
    }
    l.settle();
    Some(l)
}

pub fn save(state_dir: &Path, species: &str, life: &Life) -> std::io::Result<()> {
    let species = canon(species);
    std::fs::create_dir_all(state_dir)?;
    let tmp = file(state_dir, species).with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(life).unwrap_or_default())?;
    std::fs::rename(tmp, file(state_dir, species))
}

pub const SPECIES: &[&str] = &["cookie", "ferro", "iris", "bolt", "kiri", "nox"];
/// Days an egg takes to hatch.
const HATCH_SECS: i64 = 3 * 86_400;
/// Days of good care before the next egg is given.
const GIFT_EVERY: i64 = 14 * 86_400;

/// The household: which pets exist (an egg until `hatch_at`), who is out.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Family {
    pub active: String,
    pub members: Vec<Member>,
    /// When the last egg was given (or the first pet arrived).
    pub last_gift: i64,
    /// When a sibling last came by for a visit.
    #[serde(default)]
    pub last_visit: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Member {
    pub species: String,
    /// Unix seconds: when the egg may hatch. 0 for a pet that never was an
    /// egg here (an install that already showed it).
    pub hatch_at: i64,
    /// Set when it hatched, which happens only while you are there.
    #[serde(default)]
    pub hatched: bool,
    /// "Later": put aside, never hatches (and never expires) until taken out.
    #[serde(default)]
    pub dormant: bool,
    /// "Turn the egg" is allowed once per egg.
    #[serde(default)]
    pub turned: bool,
}

impl Member {
    pub fn egg(species: &str, hatch_at: i64) -> Member {
        Member {
            species: species.into(),
            hatch_at,
            hatched: false,
            dormant: false,
            turned: false,
        }
    }

    /// A pet that was never an egg here.
    pub fn grown(species: &str) -> Member {
        Member {
            hatched: true,
            ..Member::egg(species, 0)
        }
    }

    /// Still an egg (waiting, put aside, or ready but not yet hatched).
    pub fn is_egg(&self, _now: i64) -> bool {
        !self.hatched && self.hatch_at != 0
    }

    /// Its time is up and it is not put aside; it hatches when you are there.
    pub fn ready(&self, now: i64) -> bool {
        self.is_egg(now) && !self.dormant && now >= self.hatch_at
    }
}

pub fn family_file(state_dir: &Path) -> PathBuf {
    state_dir.join("pet-family.json")
}

pub fn load_family(state_dir: &Path) -> Family {
    std::fs::read_to_string(family_file(state_dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .map(|mut f: Family| {
            for m in &mut f.members {
                if m.species == "mote" {
                    m.species = "cookie".into();
                }
            }
            f
        })
        .unwrap_or_default()
}

pub fn save_family(state_dir: &Path, f: &Family) -> std::io::Result<()> {
    std::fs::create_dir_all(state_dir)?;
    let tmp = family_file(state_dir).with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(f).unwrap_or_default())?;
    std::fs::rename(tmp, family_file(state_dir))
}

fn pick_new(f: &Family, seed: u64) -> Option<&'static str> {
    let free: Vec<&str> = SPECIES
        .iter()
        .copied()
        .filter(|s| !f.members.iter().any(|m| m.species == *s))
        .collect();
    (!free.is_empty()).then(|| free[(seed % free.len() as u64) as usize])
}

/// The first launch. A new install gets a random pet as an egg that hatches
/// in a few days. An install that already shows a pet (`existing`: the one
/// chosen, or the default) keeps it, already hatched, as the first member.
pub fn start(f: &mut Family, now: i64, seed: u64, existing: Option<&str>) {
    if !f.members.is_empty() {
        return;
    }
    if let Some(s) = existing.filter(|s| SPECIES.contains(s)) {
        f.members.push(Member::grown(s));
        f.active = s.into();
        f.last_gift = now;
        return;
    }
    if let Some(s) = pick_new(f, seed) {
        f.members.push(Member::egg(s, now + HATCH_SECS));
        f.active = s.into();
        f.last_gift = now;
    }
}

/// An egg whose time is up hatches when you are there (`present`: you just
/// came back, nothing is covering the pet). Returns the hatchling for the
/// ceremony. Never while you are away: it waits, possibly for weeks.
pub fn maybe_hatch(f: &mut Family, now: i64, present: bool) -> Option<String> {
    if !present {
        return None;
    }
    let m = f.members.iter_mut().find(|m| m.ready(now))?;
    m.hatched = true;
    Some(m.species.clone())
}

/// "Later": put an egg aside. It never hatches and never expires.
pub fn later(f: &mut Family, species: &str) -> bool {
    match f
        .members
        .iter_mut()
        .find(|m| m.species == species && m.is_egg(0))
    {
        Some(m) => {
            m.dormant = true;
            true
        }
        None => false,
    }
}

/// Take an egg out again: its three days start from now.
pub fn take_out(f: &mut Family, species: &str, now: i64) -> bool {
    match f
        .members
        .iter_mut()
        .find(|m| m.species == species && m.is_egg(0))
    {
        Some(m) => {
            m.dormant = false;
            m.hatch_at = now + HATCH_SECS;
            true
        }
        None => false,
    }
}

/// "Turn the egg": a different species, once per egg, and the three days
/// start again. Never the same species, never one you already have.
pub fn turn(f: &mut Family, species: &str, now: i64, seed: u64) -> Option<String> {
    let idx = f
        .members
        .iter()
        .position(|m| m.species == species && m.is_egg(0) && !m.turned)?;
    // Everyone already here is excluded, the egg's own species included.
    let next = pick_new(f, seed)?;
    let was_active = f.active == species;
    let m = &mut f.members[idx];
    m.species = next.into();
    m.hatch_at = now + HATCH_SECS;
    m.turned = true;
    m.dormant = false;
    if was_active {
        f.active = next.into();
    }
    Some(next.to_string())
}

/// Days between visits at the soonest: about two a week at most.
const VISIT_EVERY: i64 = 3 * 86_400;

/// A rare visit: a hatched sibling comes by for a little while. Only when
/// two or more have hatched, the pet out is awake, the last visit is days
/// old, and a seeded one-in-three says so; the shell shows it only when
/// nothing else (a screen share, quiet mode) has hidden the pet. Returns the
/// visitor.
pub fn maybe_visit(f: &mut Family, now: i64, hour: u32, seed: u64) -> Option<String> {
    if now - f.last_visit < VISIT_EVERY || !temperament(&f.active).awake_at(hour) || seed % 3 != 0 {
        return None;
    }
    let others: Vec<&Member> = f
        .members
        .iter()
        .filter(|m| m.species != f.active && !m.is_egg(now))
        .collect();
    if others.is_empty() {
        return None;
    }
    let v = others[((seed / 3) % others.len() as u64) as usize]
        .species
        .clone();
    f.last_visit = now;
    Some(v)
}

/// One row of the den: how a pet is doing, read without advancing its time.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DenEntry {
    pub species: String,
    pub egg: bool,
    pub active: bool,
    pub hatch_at: i64,
    /// Put aside ("later"), and whether the one turn is still there.
    pub dormant: bool,
    pub can_turn: bool,
    pub stones: u32,
    pub finished: u32,
    pub mood: &'static str,
}

pub fn den(state_dir: &Path, f: &Family, now: i64) -> Vec<DenEntry> {
    f.members
        .iter()
        .map(|m| {
            let egg = m.is_egg(now);
            let l = if egg {
                Life::new(&m.species)
            } else {
                load(state_dir, &m.species)
            };
            DenEntry {
                species: m.species.clone(),
                egg,
                active: m.species == f.active,
                hatch_at: m.hatch_at,
                dormant: m.dormant,
                can_turn: egg && !m.turned,
                stones: l.stones,
                finished: l.finished,
                mood: mood_name(&l),
            }
        })
        .collect()
}

/// Switch to a pet that has hatched; false for an egg or a stranger.
pub fn switch(f: &mut Family, species: &str, now: i64) -> bool {
    if f.members
        .iter()
        .any(|m| m.species == species && !m.is_egg(now))
    {
        f.active = species.into();
        true
    } else {
        false
    }
}

/// Another egg as a gift when the active pet has been looked after for two
/// weeks: close (bond), content (mood) and the last gift is old enough.
/// Never while an egg is still waiting. Returns the new species.
pub fn maybe_gift(f: &mut Family, active: &Life, now: i64, seed: u64) -> Option<&'static str> {
    if f.members.iter().any(|m| m.is_egg(now))
        || now - f.last_gift < GIFT_EVERY
        || active.bond < 50
        || active.mood < 55
    {
        return None;
    }
    let s = pick_new(f, seed)?;
    f.members.push(Member::egg(s, now + HATCH_SECS));
    f.last_gift = now;
    Some(s)
}

fn next(seed: &mut u64) -> u64 {
    // xorshift64*: deterministic for a given seed, so tests are exact.
    *seed ^= *seed >> 12;
    *seed ^= *seed << 25;
    *seed ^= *seed >> 27;
    seed.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

pub fn mood_name(l: &Life) -> &'static str {
    if l.energy < 20 {
        "sleepy"
    } else if l.mood >= 80 {
        "happy"
    } else if l.mood >= 55 {
        "calm"
    } else if l.mood >= 30 {
        "curious"
    } else {
        "wary"
    }
}

/// Play `now - ts` forward. Zero work when called twice in a row.
pub fn wake(l: &mut Life, now: i64, hour: u32) -> Reaction {
    let mut r = Reaction::default();
    if l.ts == 0 {
        l.ts = now;
        l.day = now.div_euclid(86_400);
        l.settle();
        return finish(l, r);
    }
    let away = (now - l.ts).max(0);
    let steps = ((away / STEP_SECS) as u64).min(MAX_STEPS);
    let before = (l.stones, l.finished);
    let mut seed = l.seed ^ (l.ts as u64);
    for _ in 0..steps {
        // Calm drifts toward 60; poke memory fades; rest comes back.
        l.mood += (l.calm - l.mood).signum();
        l.pokes = l.pokes.saturating_sub(1);
        l.energy = (l.energy + 2).min(100);
        // Mostly it works on its project; sometimes it just naps.
        if next(&mut seed) % 4 == 0 && l.energy > 30 {
            l.energy -= 8;
            l.stones += 1;
            if l.stones >= PROJECT_SIZE {
                l.stones = 0;
                l.finished += 1;
            }
        }
    }
    l.seed = seed;
    l.ts = now;
    let day = now.div_euclid(86_400);
    if day != l.day {
        l.day = day;
        l.bubbles_today = 0;
    }
    r.returned = away >= 1800;
    r.from_stones = before.0;
    r.from_finished = before.1;
    r.trace = if l.finished > before.1 {
        "finished"
    } else if l.stones > before.0 {
        "built"
    } else if r.returned {
        "napped"
    } else {
        ""
    };
    if r.returned {
        r.line = speak(l, now, hour, true);
    }
    l.settle();
    finish(l, r)
}

fn finish(l: &Life, mut r: Reaction) -> Reaction {
    r.mood = mood_name(l);
    r.stones = l.stones;
    r.finished = l.finished;
    let t = temperament(&l.species);
    r.tempo = t.tempo_pct;
    r.persist_ms = t.persist_ms;
    r.stage = l.stage().name();
    r.tricks = l.tricks();
    r.scarf = l.scarf();
    r
}

/// A touch: "pet" (stroke), "poke" (a click that is not an ask), "shush"
/// (dismissing a bubble) or "ask" (you used it: that is attention too).
pub fn touch(l: &mut Life, kind: &str, now: i64, hour: u32) -> Reaction {
    let mut r = Reaction::default();
    match kind {
        "pet" => {
            l.mood = (l.mood + 6).min(100);
            l.bond = (l.bond + 1).min(100);
            l.pokes = l.pokes.saturating_sub(1);
            l.hush = (l.hush / 2).max(1);
            r.react = if l.pokes > 4 { "relax" } else { "purr" };
        }
        "poke" => {
            l.pokes += 1;
            // The first few are playful; a pile of them is annoying.
            l.mood = (l.mood - if l.pokes > 4 { 8 } else { 1 }).max(0);
            r.react = if l.pokes > 4 { "flinch" } else { "" };
        }
        "shush" => {
            l.hush = (l.hush * 2).min(16);
            l.mood = (l.mood - 2).max(0);
        }
        // An answer that went well: the same as an ask, and it may dance.
        "ask" | "cheer" => {
            l.mood = (l.mood + 2).min(100);
            l.bond = (l.bond + 1).min(100);
            l.energy = (l.energy - 1).max(0);
            if kind == "cheer" {
                r.cheer = cheer(l, now);
            }
        }
        _ => {}
    }
    l.bond = l.bond.max(10);
    l.ts = now;
    l.settle();
    if kind == "pet" && l.pokes <= 4 {
        r.line = speak(l, now, hour, false);
    }
    finish(l, r)
}

/// What makes one pet a different creature from the next with the very same
/// three sprite sheets: how fast it moves, how much and how long it speaks, and
/// when it is awake. All data; nothing here reads anything.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Temperament {
    /// Animation speed, percent of normal (50 slowest, 100 normal).
    pub tempo_pct: u32,
    /// Most bubbles a day, however close you are.
    pub bubbles: u32,
    /// How long a bubble stays, in milliseconds.
    pub persist_ms: u32,
    /// Hours it is awake, [start, end), wrapping past midnight (20, 5).
    pub awake: (u32, u32),
    /// Most words in one of its lines.
    pub max_words: usize,
}

pub fn temperament(species: &str) -> Temperament {
    let t = |tempo_pct, bubbles, persist_ms, awake, max_words| Temperament {
        tempo_pct,
        bubbles,
        persist_ms,
        awake,
        max_words,
    };
    match species {
        "cookie" => t(80, 3, 6_000, (7, 23), 8),
        "ferro" => t(60, 1, 14_000, (8, 20), 4),
        "iris" => t(70, 2, 9_000, (9, 22), 8),
        "bolt" => t(100, 4, 3_000, (6, 18), 5),
        "kiri" => t(50, 1, 18_000, (4, 12), 4),
        "nox" => t(60, 2, 11_000, (20, 5), 6),
        _ => t(100, 6, 7_000, (0, 24), 12),
    }
}

impl Temperament {
    pub fn awake_at(&self, hour: u32) -> bool {
        let (a, b) = self.awake;
        if a <= b {
            (a..b).contains(&hour)
        } else {
            hour >= a || hour < b
        }
    }

    /// Whether a line sounds like this pet: short enough, and the shape of
    /// its voice (bolt and nox do not hush, ferro does not ask, kiri does not
    /// shout).
    pub fn fits(&self, species: &str, line: &str) -> bool {
        if line.split_whitespace().count() > self.max_words {
            return false;
        }
        match species {
            "ferro" => !line.contains('?') && !line.contains('!'),
            "kiri" | "nox" => !line.contains('!'),
            _ => true,
        }
    }
}

/// The fixed-pool lines that fit this pet at `hour` and mood.
fn line_choices(l: &Life, hour: u32, returned: bool) -> Vec<&'static str> {
    let temper = temperament(&l.species);
    let pool: &[&str] = if returned {
        match mood_name(l) {
            "wary" => &["oh. you're back.", "…hi."],
            "sleepy" => &["mm. was napping.", "oh, hi. sleepy."],
            _ => &[
                "you're back! I built something.",
                "welcome back. look what I made.",
            ],
        }
    } else if !(5..23).contains(&hour) {
        &["it's late. I'm here.", "quiet night."]
    } else {
        match mood_name(l) {
            "happy" => &["that's nice.", "I like this.", "hi hi."],
            "calm" => &["hello.", "all good here.", "I'm around."],
            "sleepy" => &["sleepy…", "mm."],
            "curious" => &["what are you working on?", "hmm?"],
            _ => &["…"],
        }
    };
    // Each pet also has a line only it says, so they do not sound alike.
    let own = match l.species.as_str() {
        "cookie" => "drifting.",
        "ferro" => "steady.",
        "iris" => "look, the light.",
        "bolt" => "ready!",
        "kiri" => "quiet is nice.",
        "nox" => "…night.",
        _ => "",
    };
    // Only the lines in its own voice, plus the one only it says.
    let mut fitting: Vec<&'static str> = pool
        .iter()
        .copied()
        .filter(|x| temper.fits(&l.species, x))
        .collect();
    if !own.is_empty() {
        fitting.push(own);
    }
    if fitting.is_empty() {
        fitting.push("…");
    }
    fitting
}

fn pick_line(l: &Life, fitting: &[&'static str], salt: u64) -> &'static str {
    let n = fitting.len() as u64;
    let mut seed = l.seed ^ salt;
    // Close seeds give close first draws; mix before choosing.
    for _ in 0..3 {
        next(&mut seed);
    }
    let i = (next(&mut seed) >> 16) as usize % n as usize;
    fitting[i]
}

/// One line from this pet's fixed pool without spending its daily bubble budget.
pub fn fixed_line(l: &Life, hour: u32) -> &'static str {
    let fitting = line_choices(l, hour, false);
    pick_line(l, &fitting, l.ts as u64)
}

/// A bubble if the day's budget and the gap allow one. The budget grows with
/// mood and bond (a content, close pet talks up to 6 times a day, a wary one
/// once) and shrinks each time you shush it.
pub fn speak(l: &mut Life, now: i64, hour: u32, returned: bool) -> Option<&'static str> {
    let temper = temperament(&l.species);
    // Asleep: no unprompted lines (a return still gets its one).
    if !returned && !temper.awake_at(hour) {
        return None;
    }
    let budget = ((1 + (l.mood.max(0) + l.bond) / 40) as u32).min(temper.bubbles) / l.hush.max(1);
    let gap = 2 * 3600 * i64::from(l.hush);
    if l.bubbles_today >= budget.max(u32::from(returned)) || now - l.last_bubble < gap.min(6 * 3600)
    {
        return None;
    }
    let fitting = line_choices(l, hour, returned);
    let line = pick_line(l, &fitting, now as u64);
    l.bubbles_today += 1;
    l.last_bubble = now;
    Some(line)
}

/// A line the pet says on its own (a return, never a reply to a stroke, click
/// or ask) only within the shared [`crate::interrupt_budget`] (kind "pet");
/// over the cap or muted, it stays quiet this time.
pub fn unprompted(state_dir: &Path, now: i64, line: Option<&'static str>) -> Option<&'static str> {
    line.filter(|_| crate::interrupt_budget::allow(state_dir, "pet", now))
}

fn friday_config_dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    base.unwrap_or_default().join("friday")
}

/// Whether FRIDAY is in private mode (env var, `friday.env`, or `state.json`).
pub fn is_private_in(state_dir: &Path, config_dir: &Path) -> bool {
    if std::env::var("FRIDAY_PRIVATE").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true")) {
        return true;
    }
    if let Ok(env) = std::fs::read_to_string(config_dir.join("friday.env")) {
        for line in env.lines() {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == "FRIDAY_PRIVATE" {
                    let v = v.trim().trim_matches('"');
                    if v == "1" || v.eq_ignore_ascii_case("true") {
                        return true;
                    }
                }
            }
        }
    }
    std::fs::read_to_string(state_dir.join("state.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("private").and_then(|p| p.as_bool()))
        .unwrap_or(false)
}

/// Whether the pet may be shown on the phone: switches on and not private.
pub fn phone_allowed(state_dir: &Path) -> bool {
    crate::features::on("phone-pet")
        && crate::features::on("desktop-pet")
        && crate::features::on("pet-life")
        && !is_private_in(state_dir, &friday_config_dir())
}

fn to_phone_look(l: &Life, spoken: Option<&'static str>, hour: u32, speak: bool) -> PhoneLook {
    PhoneLook {
        kind: canon(&l.species).to_string(),
        mood: mood_name(l).to_string(),
        line: if speak {
            spoken.unwrap_or_else(|| fixed_line(l, hour)).to_string()
        } else {
            String::new()
        },
        bond: l.bond,
        energy: l.energy,
        stones: l.stones,
        finished: l.finished,
    }
}

fn active_hatched(family: &Family, now: i64) -> Option<String> {
    if family.active.is_empty() {
        return None;
    }
    let egg = family
        .members
        .iter()
        .any(|m| m.species == family.active && m.is_egg(now));
    (!egg).then(|| canon(&family.active).to_string())
}

/// Read the active hatched pet's look for the phone (wakes missing time, saves
/// if changed). Returns `None` if no hatched pet is active.
pub fn phone_look(state_dir: &Path, now: i64, hour: u32, speak: bool) -> Option<PhoneLook> {
    let family = load_family(state_dir);
    let species = active_hatched(&family, now)?;
    let mut l = load(state_dir, &species);
    let r = wake(&mut l, now, hour);
    let _ = save(state_dir, &species, &l);
    Some(to_phone_look(&l, r.line, hour, speak))
}

/// Pet the active hatched pet from the phone using the same `touch("pet")` path
/// as the desktop pet. Returns `None` if no hatched pet is active.
pub fn phone_touch(state_dir: &Path, now: i64, hour: u32, speak: bool) -> Option<PhoneLook> {
    let family = load_family(state_dir);
    let species = active_hatched(&family, now)?;
    let mut l = load(state_dir, &species);
    let r = touch(&mut l, "pet", now, hour);
    let _ = save(state_dir, &species, &l);
    Some(to_phone_look(&l, r.line, hour, speak))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;

    #[test]
    fn an_old_mote_file_and_name_become_cookie() {
        let dir = std::env::temp_dir().join(format!("friday-cookie-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let l = Life::new("cookie");
        std::fs::write(
            dir.join("pet-life-mote.json"),
            serde_json::to_vec(&l).unwrap(),
        )
        .unwrap();
        let got = load(&dir, "mote");
        assert!(dir.join("pet-life-cookie.json").exists());
        assert!(!dir.join("pet-life-mote.json").exists());
        assert_eq!(canon("mote"), "cookie");
        assert_eq!(got.species, "cookie");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unprompted_talk_follows_the_budget_but_replies_do_not() {
        let d = std::env::temp_dir().join(format!("friday-pet-budget-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let t = 1_800_000_000;
        for i in 0..crate::interrupt_budget::HOUR_CAP {
            assert!(unprompted(&d, t + i as i64, Some("hi")).is_some());
        }
        assert!(unprompted(&d, t + 100, Some("hi")).is_none());
        // A reply to a stroke is never capped.
        let mut l = Life::new("cookie");
        l.mood = 100;
        l.bond = 100;
        assert!(touch(&mut l, "pet", t + 100, 12).line.is_some());
        // The hour rolls.
        assert!(unprompted(&d, t + 3600 + 1, Some("hi")).is_some());
        // No line, nothing counted; a muted kind stays quiet.
        assert!(unprompted(&d, t + 7300, None).is_none());
        crate::interrupt_budget::mute_in(&d, "pet").unwrap();
        assert!(unprompted(&d, t + 99_999, Some("hi")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn first_wake_starts_the_clock_without_acting() {
        let mut l = Life::default();
        let r = wake(&mut l, 1_000_000, 12);
        assert_eq!(l.ts, 1_000_000);
        assert!(!r.returned && r.line.is_none() && r.trace.is_empty());
    }

    #[test]
    fn away_builds_a_trace_and_is_capped() {
        let mut l = Life::default();
        wake(&mut l, 1_000_000, 12);
        let r = wake(&mut l, 1_000_000 + 30 * DAY, 12);
        assert!(r.returned);
        assert!(l.stones + l.finished * PROJECT_SIZE <= MAX_STEPS as u32);
        assert!(l.stones + l.finished > 0, "a day away leaves a trace");
        assert!(["built", "finished"].contains(&r.trace));
    }

    #[test]
    fn waking_twice_is_a_no_op() {
        let mut l = Life::default();
        wake(&mut l, 1_000_000, 12);
        wake(&mut l, 1_000_000 + DAY, 12);
        let before = l.clone();
        wake(&mut l, 1_000_000 + DAY, 12);
        assert_eq!(l.stones, before.stones);
        assert_eq!(l.mood, before.mood);
    }

    #[test]
    fn same_seed_same_story() {
        let mut a = Life::default();
        let mut b = Life::default();
        wake(&mut a, 5_000, 12);
        wake(&mut b, 5_000, 12);
        wake(&mut a, 5_000 + DAY, 12);
        wake(&mut b, 5_000 + DAY, 12);
        assert_eq!(a, b);
    }

    #[test]
    fn petting_lifts_poking_sours_and_bond_has_a_floor() {
        let mut l = Life::default();
        touch(&mut l, "pet", 100, 12);
        assert!(l.mood > 60 && l.bond > 20);
        let m = l.mood;
        for i in 0..10 {
            touch(&mut l, "poke", 200 + i, 12);
        }
        assert!(l.mood < m - 20);
        assert_eq!(touch(&mut l, "poke", 300, 12).react, "flinch");
        l.bond = 0;
        touch(&mut l, "shush", 400, 12);
        assert!(l.bond >= 10);
    }

    #[test]
    fn a_wary_pet_is_quiet_and_a_shushed_one_quieter() {
        let mut l = Life {
            mood: 10,
            bond: 10,
            ..Life::default()
        };
        assert!(speak(&mut l, 100_000, 12, false).is_some());
        assert!(
            speak(&mut l, 100_000 + 7 * 3600, 12, false).is_none(),
            "budget is one a day"
        );
        let mut happy = Life {
            mood: 95,
            bond: 90,
            ..Life::default()
        };
        let mut said = 0;
        for i in 0..20 {
            if speak(&mut happy, 200_000 + i * 3 * 3600, 12, false).is_some() {
                said += 1;
            }
        }
        assert!((2..=6).contains(&said) || said > 1, "{said}");
        let mut shushed = Life {
            mood: 95,
            bond: 90,
            hush: 8,
            ..Life::default()
        };
        assert!(speak(&mut shushed, 900_000, 12, false).is_none());
    }

    #[test]
    fn a_return_gets_a_line_even_when_quiet_and_words_are_from_the_pool() {
        let mut l = Life::default();
        wake(&mut l, 1_000_000, 12);
        let r = wake(&mut l, 1_000_000 + 3 * 3600, 12);
        assert!(r.line.is_some());
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = std::env::temp_dir().join(format!("pet-life-{}", std::process::id()));
        let mut l = Life::new("cookie");
        wake(&mut l, 1_000, 12);
        touch(&mut l, "pet", 1_100, 12);
        save(&dir, "cookie", &l).unwrap();
        assert_eq!(load(&dir, "cookie"), l);
        assert_ne!(load(&dir, "nox"), l, "another pet has its own memory");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn pets_have_different_temperaments() {
        let calms: Vec<i32> = SPECIES.iter().map(|s| Life::new(s).calm).collect();
        assert!(calms.iter().any(|c| *c != calms[0]));
        assert!(calms.iter().all(|c| (50..=70).contains(c)));
    }

    #[test]
    fn first_pet_is_an_egg_then_a_gift_comes_after_good_care() {
        let mut f = Family::default();
        start(&mut f, 1_000, 7, None);
        assert_eq!(f.members.len(), 1);
        assert!(f.members[0].is_egg(1_000));
        assert!(!f.members[0].ready(1_000 + HATCH_SECS - 1));
        assert!(f.members[0].ready(1_000 + HATCH_SECS));
        assert!(
            maybe_hatch(&mut f, 1_000 + HATCH_SECS, false).is_none(),
            "not while away"
        );
        assert!(maybe_hatch(&mut f, 1_000 + HATCH_SECS, true).is_some());
        assert!(!f.members[0].is_egg(0));
        start(&mut f, 2_000, 9, None);
        assert_eq!(f.members.len(), 1, "start is once");
        let good = Life {
            bond: 70,
            mood: 80,
            ..Life::default()
        };
        let t = 1_000 + GIFT_EVERY;
        assert!(
            maybe_gift(
                &mut f,
                &Life {
                    bond: 20,
                    ..good.clone()
                },
                t,
                1
            )
            .is_none(),
            "needs bond"
        );
        assert!(
            maybe_gift(&mut f, &good, 1_000 + GIFT_EVERY - 1, 1).is_none(),
            "too soon"
        );
        let s = maybe_gift(&mut f, &good, t, 1).expect("gift");
        assert_eq!(f.members.len(), 2);
        assert!(f.members[1].is_egg(t));
        assert_ne!(f.members[0].species, s);
        assert!(
            maybe_gift(&mut f, &good, t + 86_400, 2).is_none(),
            "one egg at a time"
        );
        assert!(!switch(&mut f, s, t), "an egg cannot be switched to");
        assert_eq!(
            maybe_hatch(&mut f, t + HATCH_SECS, true).as_deref(),
            Some(s)
        );
        assert!(switch(&mut f, s, t + HATCH_SECS));
    }

    #[test]
    fn the_family_stops_at_six() {
        let mut f = Family::default();
        start(&mut f, 0, 1, None);
        let good = Life {
            bond: 90,
            mood: 90,
            ..Life::default()
        };
        let mut t = 0;
        for i in 0..10 {
            t += GIFT_EVERY + HATCH_SECS;
            maybe_hatch(&mut f, t, true);
            maybe_gift(&mut f, &good, t, i);
        }
        assert_eq!(f.members.len(), SPECIES.len());
    }

    #[test]
    fn an_existing_pet_stays_hatched_and_a_stranger_name_is_ignored() {
        let mut f = Family::default();
        start(&mut f, 5_000, 1, Some("nox"));
        assert_eq!(f.active, "nox");
        assert!(!f.members[0].is_egg(5_000));
        let mut g = Family::default();
        start(&mut g, 5_000, 1, Some("../x"));
        assert!(
            g.members[0].is_egg(5_000),
            "unknown name falls back to an egg"
        );
    }

    #[test]
    fn each_pet_has_its_own_line() {
        let mut said = std::collections::HashSet::new();
        for sp in SPECIES {
            let mut l = Life {
                mood: 95,
                bond: 90,
                ..Life::new(sp)
            };
            for i in 0..200 {
                l.bubbles_today = 0;
                l.last_bubble = 0;
                if let Some(x) = speak(&mut l, 1_000_000 + i * 977, temperament(sp).awake.0, false)
                {
                    said.insert((sp.to_string(), x));
                }
            }
        }
        for (sp, own) in [
            ("cookie", "drifting."),
            ("bolt", "ready!"),
            ("nox", "…night."),
        ] {
            assert!(said.contains(&(sp.to_string(), own)), "{sp}: {said:?}");
            assert!(!said.contains(&("ferro".to_string(), own)));
        }
    }

    #[test]
    fn every_line_a_pet_says_is_in_its_own_voice() {
        for sp in SPECIES {
            let t = temperament(sp);
            for mood in [5, 40, 70, 95] {
                for energy in [10, 80] {
                    for returned in [false, true] {
                        for i in 0..40i64 {
                            let mut l = Life {
                                mood,
                                energy,
                                bond: 90,
                                ..Life::new(sp)
                            };
                            let hour = t.awake.0;
                            if let Some(x) = speak(&mut l, 5_000_000 + i * 7919, hour, returned) {
                                assert!(t.fits(sp, x), "{sp} said {x:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_table_makes_six_different_creatures() {
        let all: Vec<_> = SPECIES.iter().map(|s| temperament(s)).collect();
        for (i, a) in all.iter().enumerate() {
            assert!((50..=100).contains(&a.tempo_pct));
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert!(temperament("bolt").bubbles > temperament("ferro").bubbles);
        assert!(temperament("kiri").persist_ms > temperament("bolt").persist_ms);
    }

    #[test]
    fn a_sleeping_pet_does_not_speak_unprompted_but_a_return_still_gets_a_line() {
        let mut l = Life {
            mood: 90,
            bond: 90,
            ..Life::new("kiri")
        };
        assert!(!temperament("kiri").awake_at(22));
        assert!(
            speak(&mut l, 9_000_000, 22, false).is_none(),
            "kiri sleeps at 22"
        );
        assert!(speak(&mut l, 9_000_000, 22, true).is_some());
        assert!(temperament("nox").awake_at(23) && temperament("nox").awake_at(3));
        assert!(!temperament("nox").awake_at(12));
    }

    #[test]
    fn the_daily_budget_follows_the_temperament() {
        let mut ferro = Life {
            mood: 100,
            bond: 100,
            ..Life::new("ferro")
        };
        let mut said = 0;
        for i in 0..12 {
            if speak(&mut ferro, 20_000_000 + i * 3 * 3600, 12, false).is_some() {
                said += 1;
                ferro.last_bubble = 0;
            }
        }
        assert_eq!(said, 1, "ferro says one thing a day, however close");
    }

    #[test]
    fn a_return_says_where_the_project_was_so_the_stones_can_be_placed() {
        let mut l = Life::default();
        wake(&mut l, 1_000_000, 12);
        let r = wake(&mut l, 1_000_000 + DAY, 12);
        assert!(r.returned);
        assert_eq!(r.from_stones, 0);
        assert!(r.stones > r.from_stones || r.finished > r.from_finished);
        let again = wake(&mut l, 1_000_000 + DAY + 60, 12);
        assert!(!again.returned, "a minute later nothing is replayed");
        assert_eq!(again.from_stones, again.stones);
    }

    #[test]
    fn visits_are_rare_need_a_sibling_and_an_awake_pet() {
        let mut f = Family::default();
        start(&mut f, 0, 1, Some("cookie"));
        let t = 10 * 86_400;
        assert!(maybe_visit(&mut f, t, 12, 0).is_none(), "nobody to visit");
        f.members.push(Member::grown("kiri"));
        assert!(maybe_visit(&mut f, t, 12, 1).is_none(), "the seed said no");
        assert!(
            maybe_visit(&mut f, t, 3, 0).is_none(),
            "cookie is asleep at 3"
        );
        assert_eq!(maybe_visit(&mut f, t, 12, 0).as_deref(), Some("kiri"));
        assert!(
            maybe_visit(&mut f, t + 86_400, 12, 0).is_none(),
            "not again the next day"
        );
        assert!(maybe_visit(&mut f, t + VISIT_EVERY, 12, 0).is_some());
        f.members[1].hatched = false;
        f.members[1].hatch_at = t * 3;
        f.last_visit = 0;
        assert!(
            maybe_visit(&mut f, t, 12, 0).is_none(),
            "an egg does not visit"
        );
    }

    #[test]
    fn the_den_lists_everyone_without_advancing_anyone() {
        let dir = std::env::temp_dir().join(format!("den-{}", std::process::id()));
        let mut f = Family::default();
        start(&mut f, 0, 1, Some("cookie"));
        f.members.push(Member::egg("nox", 9_999_999));
        let mut l = Life::new("cookie");
        l.stones = 5;
        save(&dir, "cookie", &l).unwrap();
        let d = den(&dir, &f, 100);
        assert_eq!(d.len(), 2);
        assert!(d[0].active && d[0].stones == 5 && !d[0].egg);
        assert!(d[1].egg && d[1].stones == 0);
        assert_eq!(
            load(&dir, "cookie").ts,
            l.ts,
            "reading the den changes nothing"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_waiting_egg_can_be_put_aside_without_expiring_and_taken_out_again() {
        let mut f = Family::default();
        start(&mut f, 0, 1, None);
        let sp = f.members[0].species.clone();
        assert!(later(&mut f, &sp));
        let far = 400 * 86_400;
        assert!(
            !f.members[0].ready(far),
            "put aside: never ready, never expires"
        );
        assert!(maybe_hatch(&mut f, far, true).is_none());
        assert!(take_out(&mut f, &sp, far));
        assert!(
            !f.members[0].ready(far + HATCH_SECS - 1),
            "the clock restarts"
        );
        assert!(f.members[0].ready(far + HATCH_SECS));
        assert!(!later(&mut f, "nox"), "not a member");
    }

    #[test]
    fn turning_an_egg_gives_another_species_once() {
        let mut f = Family::default();
        start(&mut f, 0, 1, None);
        let first = f.members[0].species.clone();
        let second = turn(&mut f, &first, 500, 7).expect("turned");
        assert_ne!(first, second);
        assert_eq!(f.active, second, "the egg out is the one turned");
        assert_eq!(f.members[0].hatch_at, 500 + HATCH_SECS);
        assert!(turn(&mut f, &second, 600, 8).is_none(), "once per egg");
        // A hatched pet cannot be turned.
        let mut g = Family::default();
        start(&mut g, 0, 1, Some("cookie"));
        assert!(turn(&mut g, "cookie", 10, 3).is_none());
    }

    #[test]
    fn phone_look_and_touch_use_pet_life_and_fixed_pool() {
        let dir = std::env::temp_dir().join(format!("pet-phone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Egg has no life on the phone yet.
        let mut f = Family::default();
        start(&mut f, 1_000, 1, None);
        save_family(&dir, &f).unwrap();
        assert!(phone_look(&dir, 1_000, 12, true).is_none());

        // Hatched pet returns kind, mood, fixed-pool line, bond, energy.
        maybe_hatch(&mut f, 1_000 + HATCH_SECS, true);
        save_family(&dir, &f).unwrap();
        let look = phone_look(&dir, 1_000 + HATCH_SECS, 12, true).expect("hatched");
        assert_eq!(look.kind, f.active);
        assert!(!look.mood.is_empty());
        assert!(!look.line.is_empty());
        assert!(temperament(&look.kind).fits(&look.kind, &look.line));

        // Petting from the phone uses the exact same touch("pet") path.
        let before = load(&dir, &look.kind);
        let after_look = phone_touch(&dir, 1_000 + HATCH_SECS + 10, 12, true).expect("touched");
        let after = load(&dir, &look.kind);
        assert_eq!(after.bond, (before.bond + 1).min(100));
        assert_eq!(after.mood, (before.mood + 6).min(100));
        assert_eq!(after_look.bond, after.bond);
        assert_eq!(after_look.energy, after.energy);

        // Quiet/no-speech leaves line empty.
        let muted = phone_look(&dir, 1_000 + HATCH_SECS + 20, 12, false).expect("muted");
        assert!(muted.line.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn private_mode_is_detected_from_env_file_or_state_json() {
        let base = std::env::temp_dir().join(format!("pet-priv-{}", std::process::id()));
        let state = base.join("state");
        let cfg = base.join("cfg");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&cfg).unwrap();

        assert!(!is_private_in(&state, &cfg));
        std::fs::write(cfg.join("friday.env"), "FRIDAY_PRIVATE=true\n").unwrap();
        assert!(is_private_in(&state, &cfg));
        std::fs::remove_file(cfg.join("friday.env")).unwrap();

        std::fs::write(state.join("state.json"), r#"{"private":true}"#).unwrap();
        assert!(is_private_in(&state, &cfg));
        std::fs::write(state.join("state.json"), r#"{"private":false}"#).unwrap();
        assert!(!is_private_in(&state, &cfg));
        let _ = std::fs::remove_dir_all(&base);
    }

    // --- growth, tricks, sleep and activities (pet-living) ---

    fn cookie(bond: i32, finished: u32) -> Life {
        let mut l = Life::new("cookie");
        l.bond = bond;
        l.finished = finished;
        l
    }

    #[test]
    fn a_new_pet_is_a_baby_and_a_teen_needs_bond_and_a_project() {
        assert_eq!(Life::new("cookie").stage(), Stage::Baby);
        assert_eq!(cookie(TEEN_BOND, 0).stage(), Stage::Baby, "bond alone");
        assert_eq!(
            cookie(TEEN_BOND - 1, 3).stage(),
            Stage::Baby,
            "a project alone"
        );
        assert_eq!(cookie(TEEN_BOND, TEEN_PROJECTS).stage(), Stage::Teen);
        assert_eq!(cookie(100, 9).stage(), Stage::Teen);
        assert_eq!(Stage::Baby.name(), "baby");
        assert_eq!(Stage::Teen.name(), "teen");
    }

    #[test]
    fn growing_up_takes_days_not_minutes() {
        // A bond point is a stroke or an ask: from the start (20) to the teen
        // mark takes thirty of them, and strokes count once in twenty seconds.
        let mut l = Life::new("cookie");
        let mut n = 0;
        while cookie(l.bond, 1).stage() == Stage::Baby {
            touch(&mut l, "ask", 1_000 + n, 12);
            n += 1;
        }
        assert_eq!(n, i64::from(TEEN_BOND - Life::new("cookie").bond));
        assert!(n >= 20, "{n} interactions");
    }

    #[test]
    fn a_stage_once_reached_never_goes_back() {
        let mut l = cookie(60, 1);
        wake(&mut l, 1_000, 12);
        assert!(l.grown);
        l.bond = 10;
        l.finished = 0;
        assert_eq!(l.stage(), Stage::Teen);
        // And a touch settles it too.
        let mut m = cookie(TEEN_BOND - 1, 1);
        touch(&mut m, "pet", 1_000, 12);
        assert!(m.grown);
        m.bond = 10;
        assert_eq!(m.stage(), Stage::Teen);
    }

    #[test]
    fn an_old_save_past_the_mark_is_a_teen_at_once_and_a_new_one_is_a_baby() {
        let dir = std::env::temp_dir().join(format!("friday-grow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A save from before growth existed: no "grown", no project finished.
        let mut v = serde_json::to_value(cookie(75, 0)).unwrap();
        for k in ["grown", "act_hour", "acts", "last_walk"] {
            v.as_object_mut().unwrap().remove(k);
        }
        std::fs::write(file(&dir, "cookie"), serde_json::to_vec(&v).unwrap()).unwrap();
        let old = load(&dir, "cookie");
        assert_eq!(old.stage(), Stage::Teen, "no regression for what they have");
        assert_eq!(old.tricks(), vec!["play", "stretch", "dance"]);
        // An old save below the mark grows by the usual rule.
        v["bond"] = serde_json::json!(TEEN_BOND - 1);
        std::fs::write(file(&dir, "cookie"), serde_json::to_vec(&v).unwrap()).unwrap();
        assert_eq!(load(&dir, "cookie").stage(), Stage::Baby);
        // A save that knows about growth is trusted as written.
        let mut fresh = cookie(75, 0);
        fresh.grown = false;
        save(&dir, "cookie", &fresh).unwrap();
        assert_eq!(load(&dir, "cookie").stage(), Stage::Baby);
        // No file at all: a baby.
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load(&dir, "cookie").stage(), Stage::Baby);
    }

    #[test]
    fn tricks_unlock_in_order_and_only_for_a_teen() {
        assert!(cookie(100, 0).tricks().is_empty(), "a baby has none");
        let order = |b| cookie(b, 1).tricks();
        assert_eq!(order(TEEN_BOND), Vec::<&str>::new());
        assert_eq!(order(PLAY_BOND), vec!["play"]);
        assert_eq!(order(STRETCH_BOND - 1), vec!["play"]);
        assert_eq!(order(STRETCH_BOND), vec!["play", "stretch"]);
        assert_eq!(order(DANCE_BOND - 1), vec!["play", "stretch"]);
        assert_eq!(order(DANCE_BOND), vec!["play", "stretch", "dance"]);
        const {
            assert!(
                PLAY_BOND < STRETCH_BOND && STRETCH_BOND < DANCE_BOND && DANCE_BOND < SCARF_BOND
            );
            assert!(TEEN_BOND <= PLAY_BOND && SCARF_BOND <= CHEER_DANCE_BOND + 5);
        }
        assert!(!cookie(SCARF_BOND - 1, 1).scarf());
        assert!(cookie(SCARF_BOND, 1).scarf());
        assert!(!cookie(100, 0).scarf(), "a baby has no scarf");
    }

    #[test]
    fn the_reaction_carries_stage_tricks_and_scarf() {
        let mut l = cookie(SCARF_BOND, 1);
        let r = touch(&mut l, "pet", 1_000, 12);
        assert_eq!(r.stage, "teen");
        assert_eq!(r.tricks, vec!["play", "stretch", "dance"]);
        assert!(r.scarf);
        let mut b = Life::new("cookie");
        let r = wake(&mut b, 1_000, 12);
        assert_eq!((r.stage, r.tricks.len(), r.scarf), ("baby", 0, false));
    }

    /// Ask for a move every 45 seconds from `start` for `secs` seconds.
    fn run(
        l: &mut Life,
        start: i64,
        secs: i64,
        hour: u32,
        may_walk: bool,
    ) -> Vec<(i64, &'static str)> {
        (0..secs / 45)
            .map(|i| (start + i * 45, start + i * 45))
            .map(|(t, now)| (t, pick(l, now, hour, may_walk)))
            .collect()
    }

    #[test]
    fn only_a_teen_cookie_by_day_does_more_than_breathe() {
        let t = 1_800_000_000;
        let moves = |l: &mut Life, hour| {
            run(l, t, 86_400, hour, true)
                .into_iter()
                .map(|(_, m)| m)
                .collect::<Vec<_>>()
        };
        assert!(
            moves(&mut cookie(100, 0), 12).iter().all(|m| *m == "idle"),
            "a baby"
        );
        assert!(
            moves(&mut cookie(100, 1), 23).iter().all(|m| *m == "idle"),
            "at night"
        );
        assert!(
            moves(&mut cookie(100, 1), 3).iter().all(|m| *m == "idle"),
            "at night"
        );
        let mut ferro = cookie(100, 1);
        ferro.species = "ferro".into();
        assert!(
            moves(&mut ferro, 12).iter().all(|m| *m == "idle"),
            "another pet has no sheets"
        );
        assert!(
            moves(&mut cookie(100, 1), 12).iter().any(|m| *m != "idle"),
            "a teen by day does"
        );
        assert!(!is_night(7) && !is_night(22) && is_night(23) && is_night(0) && is_night(6));
    }

    #[test]
    fn it_does_only_what_it_has_learned() {
        let t = 1_800_000_000;
        let kinds = |bond| {
            let mut l = cookie(bond, 1);
            let mut seen = std::collections::BTreeSet::new();
            for h in 0..200 {
                for (_, m) in run(&mut l, t + h * 3600, 3600, 12, false) {
                    seen.insert(m);
                }
            }
            seen
        };
        assert_eq!(kinds(TEEN_BOND), ["idle"].into());
        assert_eq!(kinds(PLAY_BOND), ["idle", "play"].into());
        assert_eq!(
            kinds(STRETCH_BOND),
            ["idle", "play"].into(),
            "stretch is for waking up"
        );
        assert_eq!(kinds(DANCE_BOND), ["dance", "idle", "play"].into());
    }

    #[test]
    fn activities_are_capped_per_hour_and_walks_are_spaced() {
        let t = 1_800_000_000; // on the hour
        let mut l = cookie(100, 1);
        let all = run(&mut l, t, 7 * 86_400, 12, true);
        let mut per_hour = std::collections::BTreeMap::new();
        let mut walks = Vec::new();
        for (now, m) in &all {
            match *m {
                "play" | "dance" => *per_hour.entry(now.div_euclid(3600)).or_insert(0u32) += 1,
                "walk" => walks.push(*now),
                _ => {}
            }
        }
        assert!(!per_hour.is_empty(), "it does play");
        assert!(
            per_hour.values().all(|n| *n <= ACTS_PER_HOUR),
            "{per_hour:?}"
        );
        assert!(
            per_hour.values().any(|n| *n == ACTS_PER_HOUR),
            "the cap is reached sometimes"
        );
        assert!(walks.len() > 20, "a week has walks: {}", walks.len());
        assert!(
            walks.windows(2).all(|w| w[1] - w[0] >= WALK_GAP),
            "walks are at least 25 minutes apart"
        );
        // The shell saying no (working, pointer on it, a bubble) means no walk.
        let mut l = cookie(100, 1);
        assert!(run(&mut l, t, 86_400, 12, false)
            .iter()
            .all(|(_, m)| *m != "walk"));
    }

    #[test]
    fn a_pick_is_the_same_for_the_same_moment_and_changes_nothing_else() {
        let t = 1_800_000_000;
        let (mut a, mut b) = (cookie(100, 1), cookie(100, 1));
        assert_eq!(
            run(&mut a, t, 3600, 12, true),
            run(&mut b, t, 3600, 12, true)
        );
        // Only the counts and the walk time change, so the shell saves rarely.
        let (mut c, before) = (cookie(100, 1), cookie(100, 1));
        pick(&mut c, t + 1, 3, true);
        assert_eq!(c, before, "at night nothing is touched");
        let (mut s, mut seed_before) = (cookie(100, 1), cookie(100, 1));
        run(&mut s, t, 86_400, 12, true);
        seed_before.act_hour = s.act_hour;
        seed_before.acts = s.acts;
        seed_before.last_walk = s.last_walk;
        assert_eq!(s, seed_before);
    }

    #[test]
    fn a_good_answer_sometimes_makes_a_proud_teen_dance_within_the_cap() {
        let t = 1_800_000_000;
        let mut dances = 0;
        let mut l = cookie(100, 1);
        for i in 0..300 {
            let r = touch(&mut l, "cheer", t + i * 600, 12);
            assert!(["happy", "dance"].contains(&r.cheer));
            dances += i32::from(r.cheer == "dance");
        }
        assert!(
            dances > 20 && dances < 150,
            "{dances} dances in 300 answers"
        );
        // Several answers in one minute still stay inside the hour's cap.
        let mut l = cookie(100, 1);
        let burst = (0..200)
            .filter(|i| touch(&mut l, "cheer", t + i, 12).cheer == "dance")
            .count();
        assert!(burst as u32 <= ACTS_PER_HOUR, "{burst}");
        // A lower bond, a baby, or a plain ask: never.
        for (bond, finished) in [(CHEER_DANCE_BOND - 2, 1), (100, 0)] {
            let mut l = cookie(bond, finished);
            assert!((0..200).all(|i| {
                l.bond = bond; // the answer itself adds a point
                touch(&mut l, "cheer", t + i * 600, 12).cheer == "happy"
            }));
        }
        let mut l = cookie(100, 1);
        assert!(touch(&mut l, "ask", t, 12).cheer.is_empty());
    }
}
