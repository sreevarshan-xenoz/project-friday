//! Standing tasks: "every morning at 8, tell me what's on my calendar",
//! "when the battery drops below 20%, tell me".
//!
//! A task is a goal plus a trigger, kept in `standing.json` beside
//! `state.json` (owner-readable only). The daemon checks the file every
//! [`TICK`], and when a task is due it runs the goal the way the person's own
//! ask runs: through `friday ask`, so it gets the same consent classes,
//! secret masking, egress log, notification and answer history. A destructive
//! step still stops and asks; nobody has said yes to it in advance.
//!
//! `friday tasks` lists, pauses, resumes and deletes by editing the same file.
//!
//! On Windows there is no `friday` CLI: the tray is what asks, so a due goal
//! goes into `standing-due.jsonl` and the tray runs it as an ask of its own
//! (its Tasks page edits `standing.json`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{Datelike, Duration as Span, Local, NaiveDateTime, TimeZone, Timelike, Weekday};
use serde::{Deserialize, Serialize};

/// How often the daemon looks for a due task.
pub const TICK: Duration = Duration::from_secs(20);
/// Most tasks one person can have.
pub const MAX_TASKS: usize = 20;
/// Longest goal, in characters.
pub const MAX_GOAL: usize = 300;
/// Shortest repeat interval, in minutes.
pub const MIN_EVERY_MINUTES: u32 = 5;
/// A daily task missed while the computer was off still runs if it is at most
/// this late; later than that it waits for tomorrow.
const CATCH_UP: Span = Span::hours(6);

/// When a task runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Trigger {
    /// Every day (or weekday) at a local time.
    Daily {
        hour: u8,
        minute: u8,
        #[serde(default)]
        weekdays_only: bool,
    },
    /// Every so many minutes, counted from the last run.
    Every { minutes: u32 },
    /// Once each time the battery falls under `percent` while unplugged.
    BatteryBelow { percent: u8 },
    /// Once, at `at` (unix seconds): a reminder. Removed after it runs.
    Once { at: i64 },
    /// Each time a download finishes: a new finished file in Downloads.
    DownloadDone,
    /// Each time the file at `path` changes (or appears).
    FileChanged { path: String },
    /// Each time an app (a program by name, like `firefox`) starts.
    AppOpens { app: String },
    /// Each time the person's own `command` starts failing (it passed
    /// on the look before, and now exits with an error; one already failing
    /// when first seen is only noted); checked every
    /// `minutes`. Made only by `friday guard`, never by the model.
    CheckFails { command: String, minutes: u32 },
    /// Each time the web page at `url` reads differently than at the last
    /// look, every `minutes`. Tells, never acts (`friday watch`).
    PageChanges {
        url: String,
        #[serde(default = "watch_minutes")]
        minutes: u32,
    },
}

fn watch_minutes() -> u32 {
    crate::page_watch::DEFAULT_MINUTES
}

impl Trigger {
    /// A short phrase for lists: "every day at 08:00".
    pub fn describe(&self) -> String {
        match self {
            Trigger::Daily {
                hour,
                minute,
                weekdays_only,
            } => format!(
                "every {} at {hour:02}:{minute:02}",
                if *weekdays_only { "weekday" } else { "day" }
            ),
            Trigger::Every { minutes } if minutes % 60 == 0 => match minutes / 60 {
                1 => "every hour".to_string(),
                h => format!("every {h} hours"),
            },
            Trigger::Every { minutes } => format!("every {minutes} minutes"),
            Trigger::BatteryBelow { percent } => format!("when the battery is under {percent}%"),
            Trigger::Once { at } => {
                format!("once at {}", local_naive(*at).format("%H:%M on %-d %b"))
            }
            Trigger::DownloadDone => "when a download finishes".to_string(),
            Trigger::FileChanged { path } => format!("when {path} changes"),
            Trigger::AppOpens { app } => format!("when {app} opens"),
            Trigger::CheckFails { command, minutes } => {
                format!("when `{command}` starts failing (checked every {minutes} minutes)")
            }
            Trigger::PageChanges { url, minutes } => format!(
                "when {} changes (looked at every {minutes} minutes)",
                crate::page_watch::short_name(url)
            ),
        }
    }

    /// Fires on something happening on this computer, not on the clock.
    pub fn is_event(&self) -> bool {
        matches!(
            self,
            Trigger::DownloadDone
                | Trigger::FileChanged { .. }
                | Trigger::AppOpens { .. }
                | Trigger::CheckFails { .. }
        )
    }

    fn valid(&self) -> Result<(), String> {
        match self {
            Trigger::Daily { hour, minute, .. } if *hour > 23 || *minute > 59 => {
                Err("that is not a time of day".into())
            }
            Trigger::Every { minutes } if *minutes < MIN_EVERY_MINUTES => Err(format!(
                "the shortest repeat is every {MIN_EVERY_MINUTES} minutes"
            )),
            Trigger::Every { minutes } if *minutes > 7 * 24 * 60 => {
                Err("the longest repeat is once a week".into())
            }
            Trigger::BatteryBelow { percent } if !(1..=99).contains(percent) => {
                Err("the battery level must be between 1 and 99%".into())
            }
            Trigger::FileChanged { path }
                if path.chars().count() > 300
                    || !(Path::new(path).is_absolute() || path.starts_with("~/")) =>
            {
                Err("name the file by its full path".into())
            }
            Trigger::AppOpens { app }
                if app.is_empty()
                    || app.chars().count() > 40
                    || !app
                        .chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.')) =>
            {
                Err("name the app by its program name, like firefox".into())
            }
            Trigger::CheckFails { command, minutes } => {
                if command.trim().is_empty() || command.chars().count() > 200 {
                    Err("give a command of up to 200 characters".into())
                } else if !(MIN_EVERY_MINUTES..=24 * 60).contains(minutes) {
                    Err(format!("check every {MIN_EVERY_MINUTES} minutes to a day"))
                } else {
                    Ok(())
                }
            }
            Trigger::PageChanges { url, minutes } => {
                crate::page_watch::check_url(url)?;
                if !(crate::page_watch::MIN_MINUTES..=7 * 24 * 60).contains(minutes) {
                    Err(format!(
                        "look every {} minutes to a week",
                        crate::page_watch::MIN_MINUTES
                    ))
                } else {
                    Ok(())
                }
            }
            _ => Ok(()),
        }
    }
}

/// What makes a standing task a mission: a goal that lasts days, with a few
/// short notes kept from each check so the next one carries on (not starts
/// over). Runs only what can be undone, like every standing task.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mission {
    /// When it ends (unix seconds); `None` runs until it is marked done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    /// The latest notes, oldest first.
    #[serde(default)]
    pub notes: Vec<String>,
    /// What the person told it since (`friday mission say`), kept for the
    /// rest of the mission and shown to every look, newest last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steer: Vec<String>,
    /// The mission card (`friday mission card`): what done looks like, the
    /// folders its looks may touch, and the most steps and tokens a look may
    /// use. Missions saved before the card load with none of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_when: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_steps: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    /// The one standing consent it holds (one of [`CONSENTS`]); it lasts as
    /// long as the mission and `friday panic` or private mode ends it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent: Option<String>,
    /// Steps parked until something is there (`friday mission wait`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<crate::wait_park::Waiting>,
    /// Latest recorded stage and proof for this mission's looks. Set only
    /// from real run outcomes or recorded checks, never from an answer's claim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_stage: Option<crate::evidence_labels::Stage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_proof: Option<String>,
}

/// What a mission can be given leave to use without asking each look. Never
/// the microphone or camera, never the four things that always ask.
pub const CONSENTS: [&str; 2] = ["screen-text", "web-search"];

/// Notes kept per mission, and the longest one.
pub const MISSION_NOTES: usize = 8;
const MISSION_NOTE_CHARS: usize = 240;
/// How often a mission looks, unless told otherwise (each look is one ask).
pub const MISSION_EVERY_MINUTES: u32 = 180;

/// Instructions kept per mission.
pub const MISSION_STEER: usize = 5;

impl Mission {
    /// Whether the mission may use `name` without asking: it holds that
    /// consent, its time is not up, and neither panic nor private mode is on.
    pub fn consent_active(&self, name: &str, now: i64, revoked: bool) -> bool {
        !revoked && self.consent.as_deref() == Some(name) && self.until.is_none_or(|u| now < u)
    }

    /// Whether a look may go on: `steps` already taken, and the file it
    /// touches (if any). `0` or unset means no step limit. The error says
    /// which limit stopped it.
    pub fn check_step(&self, steps: u32, path: Option<&str>) -> Result<(), String> {
        if let Some(max) = self.max_steps.filter(|n| *n > 0) {
            if steps >= max {
                return Err(format!(
                    "This mission allows {max} steps a look and this one has used them, so it stopped here (friday mission card)."
                ));
            }
        }
        if let Some(p) = path {
            if !folder_allowed(&self.folders, p) {
                return Err(format!(
                    "{p} is outside the folders this mission may use (friday mission card). Ask for it yourself to do it."
                ));
            }
        }
        Ok(())
    }

    /// Whether a look may go on: `tokens` already used by its model calls
    /// (from `egress.jsonl`). `0` or unset means no limit.
    pub fn check_tokens(&self, tokens: u64) -> Result<(), String> {
        if let Some(max) = self.max_tokens.filter(|n| *n > 0) {
            if tokens >= u64::from(max) {
                return Err(format!(
                    "This mission allows {max} tokens a look and this one has used them, so it stopped here (friday mission card)."
                ));
            }
        }
        Ok(())
    }

    /// Records the stage and proof of the latest mission look.
    /// A `Checked` stage without non-empty proof is downgraded to `Claimed`.
    pub fn record_look(&mut self, stage: crate::evidence_labels::Stage, proof: Option<&str>) {
        use crate::evidence_labels::{short, Stage};
        let clean = proof.map(|p| short(p, 120)).filter(|p| !p.is_empty());
        match (stage, clean) {
            (Stage::Checked, Some(p)) => {
                self.last_stage = Some(Stage::Checked);
                self.last_proof = Some(p);
            }
            (Stage::Checked, None) | (Stage::Claimed, _) => {
                self.last_stage = Some(Stage::Claimed);
                self.last_proof = None;
            }
            (Stage::Planned, _) => {
                self.last_stage = Some(Stage::Planned);
                self.last_proof = None;
            }
            (Stage::Failed, p) => {
                self.last_stage = Some(Stage::Failed);
                self.last_proof = p;
            }
        }
    }

    /// Plain-English stage and proof label for this mission.
    pub fn status_label(&self, runs: u32) -> String {
        self.status_label_with(runs, crate::evidence_labels::enabled())
    }

    pub(crate) fn status_label_with(&self, runs: u32, evidence: bool) -> String {
        use crate::evidence_labels::{label, Stage};
        if !evidence {
            return if runs == 0 {
                "not run yet".into()
            } else {
                format!("{runs} look(s)")
            };
        }
        match self.last_stage {
            Some(stage) => label(stage, self.last_proof.as_deref()),
            None if runs == 0 => label(Stage::Planned, None),
            None => label(Stage::Claimed, None),
        }
    }

    /// The card, plainly: every limit on one screen.
    pub fn card(&self, goal: &str, trust: &str, now: i64) -> String {
        let runs = u32::from(!self.notes.is_empty() || self.last_stage.is_some());
        self.card_with_runs(goal, trust, runs, now)
    }

    /// The card, plainly: every limit and recorded status on one screen.
    pub fn card_with_runs(&self, goal: &str, trust: &str, runs: u32, now: i64) -> String {
        self.card_inner(goal, trust, runs, now, crate::evidence_labels::enabled())
    }

    pub(crate) fn card_inner(
        &self,
        goal: &str,
        trust: &str,
        runs: u32,
        now: i64,
        evidence: bool,
    ) -> String {
        let or = |o: Option<String>| o.unwrap_or_else(|| "not set".into());
        let ends = self.until.map_or("until you end it".to_string(), |u| {
            chrono::DateTime::from_timestamp(u, 0)
                .map(|d| d.with_timezone(&Local).format("%a %d %b %H:%M").to_string())
                .unwrap_or_default()
        });
        let consent = match &self.consent {
            Some(c) if self.consent_active(c, now, false) => {
                format!("{c} (ends with the mission; friday mission consent <id> off)")
            }
            _ => "none".into(),
        };
        let status_line = if evidence {
            format!("\nStatus: {}", self.status_label_with(runs, true))
        } else {
            String::new()
        };
        format!(
            "Mission: {goal}{status_line}
Done when: {}
Folders: {}
Ends: {ends}
Max steps a look: {}
Max tokens a look: {}
Trust level: {trust}
Standing consent: {consent}",
            or(self.done_when.clone()),
            if self.folders.is_empty() {
                "any".to_string()
            } else {
                self.folders.join(", ")
            },
            or(self.max_steps.map(|n| n.to_string())),
            or(self.max_tokens.map(|n| n.to_string())),
        )
    }

    /// Adds an instruction from the person for the next looks, dropping the
    /// oldest past the limit.
    pub fn steer_with(&mut self, text: &str) -> bool {
        let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if one.is_empty() {
            return false;
        }
        self.steer
            .push(one.chars().take(MISSION_NOTE_CHARS).collect());
        while self.steer.len() > MISSION_STEER {
            self.steer.remove(0);
        }
        for n in crate::wait_park::answered(&mut self.waits) {
            self.note(&n);
        }
        true
    }

    /// Adds a note, dropping the oldest past the limit.
    pub fn note(&mut self, text: &str) {
        let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if one.is_empty() {
            return;
        }
        self.notes
            .push(one.chars().take(MISSION_NOTE_CHARS).collect());
        while self.notes.len() > MISSION_NOTES {
            self.notes.remove(0);
        }
    }
}

/// One standing task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub goal: String,
    pub trigger: Trigger,
    #[serde(default)]
    pub paused: bool,
    /// Unix seconds.
    pub created: i64,
    #[serde(default)]
    pub last_run: Option<i64>,
    #[serde(default)]
    pub runs: u32,
    /// Battery tasks: false after firing until the battery recovers.
    #[serde(default = "yes")]
    pub armed: bool,
    /// Event tasks: what was last seen (a file's or the newest download's
    /// modified time, or 1/0 for an app running), so only a change fires.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<i64>,
    /// Set for a mission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mission: Option<Mission>,
    /// When a stall was said (unix seconds); cleared by the next run, so a
    /// stall is told once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stall_noted_at: Option<i64>,
    /// Guards only: when the check was last seen working (unix seconds),
    /// written about once an interval. A guard's `last_run` moves only when
    /// its check fails, so this is what tells it has stopped being checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_checked: Option<i64>,
}

fn yes() -> bool {
    true
}

/// The battery as the system reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

/// All tasks, as stored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Store {
    #[serde(default)]
    pub tasks: Vec<Task>,
    /// Quiet hours, start and end hour (`[22, 7]`): recurring tasks wait
    /// until they end (`friday tasks quiet 22-7`). Reminders and battery
    /// alerts still come.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet: Option<[u32; 2]>,
    /// Most task runs in a day (`friday tasks limit 50`); unset: the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_cap: Option<u32>,
    /// The day the runs below were counted on, and how many.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ran_on: Option<String>,
    #[serde(default)]
    pub ran_today: u32,
}

/// Task runs a day when the person set no limit: enough for any real use,
/// and a stop for a task gone wrong (free models have daily limits too).
pub const DEFAULT_DAILY_CAP: u32 = 50;

/// Whether `hour` is inside quiet hours `[start, end]` (which may cross midnight).
fn in_quiet(hour: u32, [start, end]: [u32; 2]) -> bool {
    if start <= end {
        (start..end).contains(&hour)
    } else {
        hour >= start || hour < end
    }
}

/// Where the tasks live: beside `state.json`.
pub fn store_path() -> PathBuf {
    crate::shell_state::ShellState::default_path().with_file_name("standing.json")
}

impl Store {
    /// A missing or unreadable file is an empty list: nothing runs by accident.
    pub fn load(path: &Path) -> Store {
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Writes the file whole, owner-only, replacing it in one step.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        let mut opts = std::fs::OpenOptions::new();
        opts.create(true).write(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        {
            use std::io::Write;
            let mut f = opts.open(&tmp)?;
            f.write_all(serde_json::to_string_pretty(self)?.as_bytes())?;
            f.sync_all()?;
        }
        // `load` read a damaged file as no tasks: keep it, they may be saved by hand.
        if std::fs::read(path)
            .is_ok_and(|b| !b.is_empty() && serde_json::from_slice::<Store>(&b).is_err())
        {
            let now = chrono::Local::now().timestamp_millis();
            std::fs::copy(path, path.with_extension(format!("json.damaged-{now}")))?;
        }
        std::fs::rename(tmp, path)
    }

    /// Adds a task. The goal must be something to do, not another schedule.
    pub fn add(&mut self, goal: &str, trigger: Trigger, now: i64) -> Result<&Task, String> {
        let goal = goal.split_whitespace().collect::<Vec<_>>().join(" ");
        if goal.is_empty() {
            return Err("say what FRIDAY should do".into());
        }
        if goal.chars().count() > MAX_GOAL {
            return Err(format!("keep it under {MAX_GOAL} characters"));
        }
        if looks_like_schedule(&goal) {
            return Err("a standing task can't create another one; say only what to do".into());
        }
        trigger.valid()?;
        if matches!(trigger, Trigger::PageChanges { .. })
            && self
                .tasks
                .iter()
                .filter(|t| matches!(t.trigger, Trigger::PageChanges { .. }))
                .count()
                >= crate::page_watch::MAX_WATCHES
        {
            return Err(format!(
                "there are already {} watched pages; stop one first",
                crate::page_watch::MAX_WATCHES
            ));
        }
        if self.tasks.len() >= MAX_TASKS {
            return Err(format!(
                "there are already {MAX_TASKS} standing tasks; delete one first"
            ));
        }
        let id = (1..)
            .map(|n| format!("t{n}"))
            .find(|id| self.tasks.iter().all(|t| &t.id != id))
            .expect("some id is free");
        self.tasks.push(Task {
            id,
            goal,
            trigger,
            paused: false,
            created: now,
            last_run: None,
            runs: 0,
            armed: true,
            mark: None,
            mission: None,
            stall_noted_at: None,
            last_checked: None,
        });
        Ok(self.tasks.last().expect("just pushed"))
    }

    /// Starts a mission: a standing task that looks every `every_minutes`
    /// until `until`, keeping notes between looks.
    pub fn add_mission(
        &mut self,
        goal: &str,
        every_minutes: u32,
        until: Option<i64>,
        now: i64,
    ) -> Result<&Task, String> {
        if let Some(u) = until {
            if u <= now {
                return Err("the end of a mission must be in the future".into());
            }
        }
        self.add(
            goal,
            Trigger::Every {
                minutes: every_minutes,
            },
            now,
        )?;
        let task = self.tasks.last_mut().expect("just pushed");
        task.mission = Some(Mission {
            until,
            ..Mission::default()
        });
        Ok(&*task)
    }
}

/// Whether a goal is itself a schedule ("every day ...", "when my battery ...",
/// "remind me ...": run, it would make another task).
fn looks_like_schedule(goal: &str) -> bool {
    let g = goal.to_lowercase();
    g.starts_with("remind me")
        || g.starts_with("every ")
        || g.starts_with("each ")
        || g.starts_with("when ")
        || g.contains(" every day")
        || g.contains(" every morning")
        || g.contains(" every hour")
        || g.starts_with("remind me every")
}

fn local_naive(ts: i64) -> NaiveDateTime {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|d| d.naive_local())
        .unwrap_or_default()
}

/// Whether `task` is due. `now` is local wall-clock time, `now_ts` the same
/// moment in unix seconds. Pure: nothing is changed.
pub fn due(task: &Task, now: NaiveDateTime, now_ts: i64, battery: Option<Battery>) -> bool {
    if task.paused {
        return false;
    }
    // Switch `missions`: with it off a mission waits, its notes kept.
    if task.mission.is_some() && !crate::features::on("missions") {
        return false;
    }
    let last = task.last_run.unwrap_or(task.created);
    // A last run more than this ahead: the clock was wrong then (a flat battery in
    // the PC), so it doesn't count. A clock a time zone off never runs it twice.
    const DAY: i64 = 24 * 3600;
    match &task.trigger {
        Trigger::Daily {
            hour,
            minute,
            weekdays_only,
        } => {
            if *weekdays_only && matches!(now.weekday(), Weekday::Sat | Weekday::Sun) {
                return false;
            }
            let Some(at) = now.date().and_hms_opt(*hour as u32, *minute as u32, 0) else {
                return false;
            };
            now >= at
                && now < at + CATCH_UP
                && (local_naive(last) < at || local_naive(last) > now + Span::seconds(DAY))
        }
        Trigger::Every { minutes } => {
            now_ts - last >= i64::from(*minutes) * 60 || last > now_ts + DAY
        }
        // The first look is at once (it only remembers the page).
        Trigger::PageChanges { minutes, .. } => {
            task.last_run.is_none()
                || now_ts - last >= i64::from(*minutes) * 60
                || last > now_ts + DAY
        }
        Trigger::BatteryBelow { percent } => {
            task.armed && battery.is_some_and(|b| !b.charging && b.percent < *percent)
        }
        // Missed while the computer was off: still said if at most CATCH_UP late.
        Trigger::Once { at } => {
            task.runs == 0 && now_ts >= *at && now_ts < *at + CATCH_UP.num_seconds()
        }
        // Decided in `tick`, from what is seen.
        Trigger::DownloadDone
        | Trigger::FileChanged { .. }
        | Trigger::AppOpens { .. }
        | Trigger::CheckFails { .. } => false,
    }
}

/// What an event task's trigger sees now: a file's or the newest finished
/// download's modified time (0: none), or 1/0 for its app running. `None`
/// when it can't be told (no Downloads folder).
pub fn observe(trigger: &Trigger) -> Option<i64> {
    if !crate::features::on("event-tasks") {
        return None;
    }
    let mtime = |p: &Path| {
        std::fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64)
    };
    let home = || std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    match trigger {
        Trigger::DownloadDone => {
            let dir = downloads_dir()?;
            Some(newest_finished(&dir, mtime))
        }
        Trigger::FileChanged { path } => {
            let p = match path.strip_prefix("~/") {
                Some(rest) => PathBuf::from(home()?).join(rest),
                None => PathBuf::from(path),
            };
            Some(mtime(&p))
        }
        Trigger::AppOpens { app } => Some(i64::from(app_running(app))),
        Trigger::CheckFails { command, minutes } if crate::features::on("guard") => {
            check_fails(command, *minutes)
        }
        _ => None,
    }
}

/// Runs the person's check at most every `minutes` (the daemon asks every
/// tick) and says 1 when it failed, 0 when it passed. A check that cannot run
/// or takes over a minute keeps what was last seen.
fn check_fails(command: &str, minutes: u32) -> Option<i64> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::Instant;
    static LAST: Mutex<Option<HashMap<String, (Instant, i64)>>> = Mutex::new(None);
    let mut guard = LAST.lock().ok()?;
    let map = guard.get_or_insert_with(HashMap::new);
    let prev = map.get(command).copied();
    if let Some((at, seen)) = prev {
        if at.elapsed() < Duration::from_secs(u64::from(minutes) * 60) {
            return Some(seen);
        }
    }
    #[cfg(unix)]
    let mut cmd = {
        let mut c = std::process::Command::new("timeout");
        c.args(["60", "sh", "-c", command]);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", command]);
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        c
    };
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        cmd.current_dir(home);
    }
    // What the check prints goes to a file only for as long as it takes to keep
    // its last lines, masked, if it failed (the guard-explainer reflex's card,
    // `reflex_kit.rs`). Nothing else keeps it. A test never writes the
    // person's state folder.
    let capture = guard_capture_dir();
    let out = capture
        .as_deref()
        .and_then(crate::reflex_kit::guard_output_file);
    cmd.stdin(std::process::Stdio::null());
    match out
        .as_ref()
        .and_then(|(f, _)| Some((f.try_clone().ok()?, f.try_clone().ok()?)))
    {
        Some((o, e)) => {
            cmd.stdout(o).stderr(e);
        }
        None => {
            cmd.stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
        }
    }
    #[cfg(unix)]
    let status = cmd.status().ok();
    // `cmd` has no `timeout`: wait up to a minute, then stop it (code 124).
    #[cfg(windows)]
    let status = (|| {
        let mut child = cmd.spawn().ok()?;
        for _ in 0..600 {
            if let Some(s) = child.try_wait().ok()? {
                return Some(s);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = child.kill();
        let _ = child.wait();
        None
    })();
    if let (Some(dir), Some((_, tmp))) = (&capture, &out) {
        // A check that could not be run or was stopped is no news: what was kept stays.
        match status.filter(|s| s.code() != Some(124)) {
            Some(s) => {
                let code = (!s.success()).then(|| s.code().unwrap_or(-1));
                crate::reflex_kit::guard_keep(dir, command, code, tmp);
            }
            None => {
                let _ = std::fs::remove_file(tmp);
            }
        }
    }
    let seen = match status {
        // `timeout` says 124 when it stopped the check: no news.
        Some(s) if s.code() == Some(124) => prev.map(|(_, v)| v),
        Some(s) => Some(i64::from(!s.success())),
        None => prev.map(|(_, v)| v),
    }?;
    map.insert(command.to_string(), (Instant::now(), seen));
    Some(seen)
}

/// Where a failed check's last lines are kept: FRIDAY's state folder, and only
/// while the `guard-explainer` reflex is there to use them; never in a test.
fn guard_capture_dir() -> Option<PathBuf> {
    (!cfg!(test) && crate::reflex_kit::guard_capture_wanted(&crate::features::config_dir()))
        .then(friday_intelligence::default_state_dir)
}

/// The newest modified time of a finished download in `dir` (0: none).
/// Files still downloading (`.part`, `.crdownload`, …) and hidden ones don't count.
fn newest_finished(dir: &Path, mtime: impl Fn(&Path) -> i64) -> i64 {
    const PARTIAL: [&str; 6] = [
        ".part",
        ".crdownload",
        ".download",
        ".partial",
        ".tmp",
        ".opdownload",
    ];
    std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .filter(|e| {
                    let n = e.file_name().to_string_lossy().to_lowercase();
                    !n.starts_with('.') && !PARTIAL.iter().any(|s| n.ends_with(s))
                })
                .map(|e| mtime(&e.path()))
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0)
}

/// The Downloads folder: `XDG_DOWNLOAD_DIR` from `user-dirs.dirs` on Linux,
/// else `~/Downloads`.
pub(crate) fn downloads_dir() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?);
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    let named = std::fs::read_to_string(config.join("user-dirs.dirs"))
        .ok()
        .and_then(|t| {
            t.lines().find_map(|l| {
                let v = l
                    .trim()
                    .strip_prefix("XDG_DOWNLOAD_DIR=")?
                    .trim_matches('"');
                Some(match v.strip_prefix("$HOME") {
                    Some(rest) => home.join(rest.trim_start_matches('/')),
                    None => PathBuf::from(v),
                })
            })
        });
    let dir = named.unwrap_or_else(|| home.join("Downloads"));
    dir.is_dir().then_some(dir)
}

/// Whether a program named `app` runs now (`firefox`, `firefox.exe`).
fn app_running(app: &str) -> bool {
    let want = app.to_lowercase();
    let want = want.trim_end_matches(".exe");
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes().values().any(|p| {
        let n = p.name().to_string_lossy().to_lowercase();
        n.trim_end_matches(".exe") == want
    })
}

/// A one-off's moment from the model's `{"kind": "at", "hour", "minute",
/// "days"}` (the next such local time, `days` later) or `{"kind": "in",
/// "minutes"}`. Other triggers pass through unchanged.
fn resolve_once(when: serde_json::Value, now: NaiveDateTime, now_ts: i64) -> serde_json::Value {
    let num = |k: &str| when.get(k).and_then(serde_json::Value::as_i64);
    let at = match when.get("kind").and_then(serde_json::Value::as_str) {
        Some("in") => num("minutes")
            .filter(|m| (1..=7 * 24 * 60).contains(m))
            .map(|m| now_ts + m * 60),
        Some("at") => (|| {
            let (h, m) = (
                u32::try_from(num("hour")?).ok()?,
                u32::try_from(num("minute").unwrap_or(0)).ok()?,
            );
            let days = num("days").unwrap_or(0).clamp(0, 7);
            let mut t = now.date().and_hms_opt(h, m, 0)? + Span::days(days);
            if t <= now {
                t += Span::days(1);
            }
            // A time the clocks skip (spring forward) is said an hour later.
            Local
                .from_local_datetime(&t)
                .earliest()
                .or_else(|| Local.from_local_datetime(&(t + Span::hours(1))).earliest())
                .map(|d| d.timestamp())
        })(),
        _ => return when,
    };
    // Unreadable: a kind serde refuses, so the tool says it couldn't tell when.
    at.map_or(
        serde_json::json!({"kind": "?"}),
        |at| serde_json::json!({"kind": "once", "at": at}),
    )
}

/// Whether a repeating task has stopped running: armed, not paused, not
/// parked, and nothing run for more than three times its interval (at least
/// 30 minutes). Returns the interval in minutes. A guard counts from its last
/// check, not its last run. Tasks with no interval (daily missions included:
/// no clear "should have run by now") are never stalled.
pub fn stalled(task: &Task, now_ts: i64) -> Option<u32> {
    let (Trigger::Every { minutes }
    | Trigger::PageChanges { minutes, .. }
    | Trigger::CheckFails { minutes, .. }) = task.trigger
    else {
        return None;
    };
    let parked = task.mission.as_ref().is_some_and(|m| !m.waits.is_empty());
    if task.paused || !task.armed || parked || minutes == 0 {
        return None;
    }
    let limit = (i64::from(minutes) * 3).max(30) * 60;
    (now_ts - last_seen(task) > limit).then_some(minutes)
}

/// When a task last ran, or for a guard last checked.
fn last_seen(task: &Task) -> i64 {
    match task.trigger {
        Trigger::CheckFails { .. } => task.last_checked,
        _ => task.last_run,
    }
    .unwrap_or(task.created)
}

/// Marks the tasks that have newly stalled and returns `(goal, what to say)`
/// for each, once: the mark clears when the task next runs.
pub fn stall_sweep(store: &mut Store, now_ts: i64) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for t in &mut store.tasks {
        if t.mission.is_some() && !crate::features::on("missions") {
            continue;
        }
        // A guard switched off isn't checking on purpose.
        if matches!(t.trigger, Trigger::CheckFails { .. })
            && !(crate::features::on("guard") && crate::features::on("event-tasks"))
        {
            continue;
        }
        let Some(minutes) = stalled(t, now_ts) else {
            continue;
        };
        if t.stall_noted_at.is_some() {
            continue;
        }
        t.stall_noted_at = Some(now_ts);
        let mins = (now_ts - last_seen(t)) / 60;
        let (done, should) = if matches!(t.trigger, Trigger::CheckFails { .. }) {
            ("been checked", "be checked")
        } else {
            ("run", "run")
        };
        let ago = if mins >= 120 {
            format!("{} hours", mins / 60)
        } else {
            format!("{mins} minutes")
        };
        out.push((
            t.goal.clone(),
            format!("has not {done} for {ago} (it should {should} every {minutes} minutes)"),
        ));
    }
    out
}

/// Re-arms battery tasks whose battery has recovered, marks the due tasks as
/// run, and returns their `(id, goal)`. The caller saves the store.
pub fn tick(
    store: &mut Store,
    now: NaiveDateTime,
    now_ts: i64,
    battery: Option<Battery>,
    seen: &dyn Fn(&Trigger) -> Option<i64>,
) -> Vec<(String, String)> {
    let mut run = Vec::new();
    let quiet_now = store.quiet.is_some_and(|q| in_quiet(now.hour(), q));
    let today = now.date().to_string();
    let mut ran_today = if store.ran_on.as_deref() == Some(today.as_str()) {
        store.ran_today
    } else {
        0
    };
    let cap = store.daily_cap.unwrap_or(DEFAULT_DAILY_CAP);
    for t in &mut store.tasks {
        if let Some(m) = t.mission.as_mut().filter(|m| !m.waits.is_empty()) {
            if crate::features::on("wait-parking") {
                for n in crate::wait_park::sweep(
                    &mut m.waits,
                    now_ts,
                    m.until,
                    &crate::wait_park::unit_is_active,
                ) {
                    m.note(&n);
                }
            }
        }
        if let Trigger::BatteryBelow { percent } = t.trigger {
            let low = battery.is_some_and(|b| !b.charging && b.percent < percent);
            if !low && battery.is_some() {
                t.armed = true;
            }
        }
        // An event task fires when what it watches changed since last seen
        // (the first look only notes it; a paused task keeps looking).
        let now_seen = if t.trigger.is_event() {
            seen(&t.trigger)
        } else {
            None
        };
        let happened = match (now_seen, t.mark) {
            (Some(v), Some(m)) => {
                !t.paused
                    && match t.trigger {
                        Trigger::AppOpens { .. } | Trigger::CheckFails { .. } => v == 1 && m == 0,
                        _ => v > m,
                    }
            }
            _ => false,
        };
        if happened || due(t, now, now_ts, battery) {
            // Quiet hours hold recurring tasks; the day's limit holds the rest.
            let recurring = matches!(
                t.trigger,
                Trigger::Daily { .. } | Trigger::Every { .. } | Trigger::PageChanges { .. }
            ) || t.trigger.is_event();
            // (A reminder is never held by the limit: it would go unsaid.)
            let reminder = matches!(t.trigger, Trigger::Once { .. });
            if (quiet_now && recurring) || (ran_today >= cap && !reminder) {
                // Held, not lost: what was seen stays new until it runs.
                continue;
            }
        }
        if now_seen.is_some() {
            t.mark = now_seen;
            // A guard's check answered: note it about once an interval, so
            // the store isn't rewritten every tick.
            if let Trigger::CheckFails { minutes, .. } = t.trigger {
                if t.last_checked
                    .is_none_or(|c| now_ts - c >= i64::from(minutes) * 60)
                {
                    t.last_checked = Some(now_ts);
                    t.stall_noted_at = None;
                }
            }
        }
        if happened || due(t, now, now_ts, battery) {
            ran_today += 1;
            t.last_run = Some(now_ts);
            t.stall_noted_at = None;
            t.runs += 1;
            if matches!(t.trigger, Trigger::BatteryBelow { .. }) {
                t.armed = false;
            }
            run.push((t.id.clone(), t.goal.clone()));
        }
    }
    if ran_today > 0 || store.ran_on.is_some() {
        store.ran_on = Some(today);
        store.ran_today = ran_today;
    }
    // A reminder is done once said, or once too late to say.
    store.tasks.retain(|t| match t.trigger {
        Trigger::Once { at } => t.runs == 0 && now_ts < at + CATCH_UP.num_seconds(),
        _ => true,
    });
    run
}

/// The battery as Windows reports it; `None` on a machine without one.
#[cfg(windows)]
pub fn read_battery() -> Option<Battery> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // SAFETY: GetSystemPowerStatus only fills the struct it is given.
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 {
        return None;
    }
    // 128: no battery; 255: unknown.
    if s.BatteryFlag & 128 != 0 || s.BatteryFlag == 255 || s.BatteryLifePercent > 100 {
        return None;
    }
    Some(Battery {
        percent: s.BatteryLifePercent,
        charging: s.ACLineStatus == 1,
    })
}

/// The battery from `/sys/class/power_supply` (the first one that reports a
/// capacity); `None` on a machine without one.
#[cfg(not(windows))]
pub fn read_battery() -> Option<Battery> {
    let dir = std::fs::read_dir("/sys/class/power_supply").ok()?;
    for entry in dir.flatten() {
        let p = entry.path();
        let kind = std::fs::read_to_string(p.join("type")).unwrap_or_default();
        if kind.trim() != "Battery" {
            continue;
        }
        let percent: u8 = std::fs::read_to_string(p.join("capacity"))
            .ok()?
            .trim()
            .parse()
            .ok()?;
        let status = std::fs::read_to_string(p.join("status")).unwrap_or_default();
        return Some(Battery {
            percent,
            // "Not charging": plugged in, held below full to spare the battery.
            charging: matches!(status.trim(), "Charging" | "Full" | "Not charging"),
        });
    }
    None
}

/// Runs a due task's goal.
#[async_trait]
pub trait Runner: Send + Sync {
    async fn run(&self, goal: &str);
}

/// Runs the goal with `friday ask`, as the person's own ask would run.
pub struct FridayAsk;

#[async_trait]
impl Runner for FridayAsk {
    async fn run(&self, goal: &str) {
        let child = tokio::process::Command::new("friday")
            .arg("ask")
            .arg(goal)
            .env("FRIDAY_STANDING", "1")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn();
        let end = match child {
            Ok(mut c) => match tokio::time::timeout(Duration::from_secs(10 * 60), c.wait()).await {
                Ok(Ok(status)) => match status.code() {
                    Some(code) => RunEnd::Exited(code),
                    None => RunEnd::Killed,
                },
                Ok(Err(_)) => RunEnd::Killed,
                // Dropped here, so kill_on_drop stops it.
                Err(_) => RunEnd::TimedOut,
            },
            Err(e) => {
                tracing::warn!("[standing] couldn't run friday ask: {e}");
                RunEnd::NotStarted
            }
        };
        if let Some(why) = unsaid_failure(end) {
            if crate::features::on("task-failure-alerts") {
                tell_failure(goal, why);
            }
        }
    }
}

/// How a standing task's `friday ask` ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunEnd {
    NotStarted,
    Exited(i32),
    Killed,
    TimedOut,
}

/// What to tell the person when a task's run failed in a way `friday ask`
/// could not say itself; `None` when it ran to the end (its answer, or its
/// own failure, already came as a notification). A quiet task that fails
/// still reaches you.
pub(crate) fn unsaid_failure(end: RunEnd) -> Option<&'static str> {
    match end {
        RunEnd::Exited(_) => None,
        RunEnd::NotStarted => Some("FRIDAY couldn't start it (is the friday command installed?)"),
        RunEnd::Killed => Some("it stopped before it finished"),
        RunEnd::TimedOut => Some("it ran for 10 minutes without an answer and was stopped"),
    }
}

/// A notification that a standing task failed, best effort (Linux).
fn tell_failure(goal: &str, why: &str) {
    tell_task("A standing task failed", "critical", goal, why);
}

/// A notice about a standing task, best effort (Linux): a failure is critical,
/// a task that has stopped running is an ordinary notice.
fn tell_task(title: &str, urgency: &str, goal: &str, why: &str) {
    if !cfg!(target_os = "linux") {
        return;
    }
    let short: String = goal.chars().take(120).collect();
    crate::notify::send(
        &["--app-name=FRIDAY", &format!("--urgency={urgency}"), "--"],
        title,
        &format!("{short}\n{why}. friday tasks lists it."),
    );
}

/// Where the daemon leaves due goals for the tray to ask (Windows).
pub fn tray_queue_path() -> PathBuf {
    store_path().with_file_name("standing-due.jsonl")
}

/// Hands the goal to the tray, one JSON line per due goal; the tray asks it
/// the way the person's own ask runs, and removes the line.
pub struct TrayQueue(pub PathBuf);

#[async_trait]
impl Runner for TrayQueue {
    async fn run(&self, goal: &str) {
        use std::io::Write;
        let line = serde_json::json!({ "goal": goal, "ts": chrono::Utc::now().timestamp() });
        let wrote = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.0)
            .and_then(|mut f| writeln!(f, "{line}"));
        if let Err(e) = wrote {
            tracing::warn!("[standing] couldn't queue for the tray: {e}");
        }
    }
}

/// Whether two records are the same task. The id alone is not enough: `Store::add` reuses
/// the smallest free `t{n}`, so a task deleted and one added while a tick runs can share it.
fn same_task(a: &Task, b: &Task) -> bool {
    a.id == b.id && a.created == b.created && a.goal == b.goal && a.trigger == b.trigger
}

/// Puts what `tick` changed (`store`, made from `before`) into `latest`, the file as it is
/// now (`friday tasks` may have edited it meanwhile). Only a task that is the same one in
/// both is touched; a reminder that was said is gone from `store` and goes from the file too
/// (or the next look would find it unrun and say it again); a task that is new in the file,
/// or has the id of one `tick` saw but is not that task, is left as it is.
fn merge_tick(latest: &mut Store, store: &Store, before: &Store) {
    for t in &store.tasks {
        if let Some(l) = latest.tasks.iter_mut().find(|l| same_task(l, t)) {
            l.last_run = t.last_run;
            l.runs = t.runs;
            l.armed = t.armed;
            l.mark = t.mark;
            l.stall_noted_at = t.stall_noted_at;
            l.last_checked = t.last_checked;
        }
    }
    latest.tasks.retain(|l| {
        store.tasks.iter().any(|t| same_task(t, l)) || !before.tasks.iter().any(|b| same_task(b, l))
    });
}

/// Checks the file every [`TICK`] and runs what is due, one task at a time.
/// The file is read each time, so `friday tasks` changes apply at once.
pub async fn run_loop(path: PathBuf, runner: std::sync::Arc<dyn Runner>) {
    let mut interval = tokio::time::interval(TICK);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        interval.tick().await;
        let mut store = Store::load(&path);
        let now = Local::now();
        let quiet_now = store.quiet.is_some_and(|q| in_quiet(now.hour(), q));
        let state = crate::shell_state::ShellState::default_path();
        if let Some(dir) = state.parent() {
            crate::calendar::heads_up(dir, now.naive_local(), quiet_now);
        }
        if store.tasks.is_empty() {
            continue;
        }
        // Low battery, battery saver or heat: what FRIDAY started on its own
        // waits for a later tick (left out here, so the file keeps it as is).
        if crate::features::on("battery-aware")
            && crate::battery_sched::defer_background(
                crate::battery_sched::read(),
                crate::battery_sched::WorkKind::Background,
            )
        {
            store.tasks.retain(|t| {
                matches!(
                    t.trigger,
                    Trigger::Once { .. } | Trigger::BatteryBelow { .. }
                )
            });
            if store.tasks.is_empty() {
                continue;
            }
        }
        let before = store.clone();
        // A check of yours (friday guard) or a look at the running programs
        // can take a while: not on an async worker, or the daemon's own
        // watchdog report could be starved on a machine with one core.
        let Ok((checked, due, stalls)) = tokio::task::spawn_blocking(move || {
            let due = tick(
                &mut store,
                now.naive_local(),
                now.timestamp(),
                read_battery(),
                &observe,
            );
            let stalls = if !quiet_now && crate::features::on("stall-notice") {
                stall_sweep(&mut store, now.timestamp())
            } else {
                Vec::new()
            };
            (store, due, stalls)
        })
        .await
        else {
            continue;
        };
        let store = checked;
        if store != before {
            // Saved before running, so a slow or crashing run is never repeated.
            // The file is re-read first: `friday tasks` may have just edited it.
            let mut latest = Store::load(&path);
            merge_tick(&mut latest, &store, &before);
            latest.ran_on = store.ran_on.clone();
            latest.ran_today = store.ran_today;
            if let Err(e) = latest.save(&path) {
                tracing::warn!("[standing] couldn't save {}: {e}", path.display());
                continue;
            }
        }
        for (goal, why) in stalls {
            let told = state
                .parent()
                .is_none_or(|dir| crate::interrupt_budget::allow(dir, "stall", now.timestamp()));
            if told {
                tell_task("A standing task has stopped running", "normal", &goal, &why);
            }
        }
        // A guard whose check just started failing is also an event for the
        // reflexes (no model; `reflex_kit.rs`): the id, the exit code, the command.
        for (id, _) in &due {
            if !crate::reflex_kit::guard_capture_wanted(&crate::features::config_dir()) {
                break;
            }
            if let Some(Trigger::CheckFails { command, .. }) = store
                .tasks
                .iter()
                .find(|t| &t.id == id)
                .map(|t| t.trigger.clone())
            {
                crate::reflex_kit::publish_guard_failed(
                    &friday_intelligence::default_state_dir(),
                    id,
                    &command,
                    now.timestamp(),
                );
            }
        }
        for (id, goal) in due {
            // A mission asks with its notes, notes what it did, and ends itself.
            let mission = Store::load(&path)
                .tasks
                .into_iter()
                .find(|t| t.id == id && t.mission.is_some());
            let Some(task) = mission else {
                // A watched page is only looked at: no ask, no model.
                let watched = Store::load(&path)
                    .tasks
                    .into_iter()
                    .find_map(|t| match t.trigger {
                        Trigger::PageChanges { url, .. } if t.id == id => Some(url),
                        _ => None,
                    });
                if let Some(url) = watched {
                    crate::page_watch::look(&id, &url).await;
                    continue;
                }
                tracing::info!("[standing] running {id}");
                runner.run(&goal).await;
                continue;
            };
            if task
                .mission
                .as_ref()
                .and_then(|m| m.until)
                .is_some_and(|u| Local::now().timestamp() >= u)
            {
                finish_mission(&path, &id);
                continue;
            }
            tracing::info!("[standing] checking mission {id}");
            let before_ms = last_goal_completed_ms();
            set_look(Some(&id));
            runner.run(&mission_prompt(&task)).await;
            let token_stop = look_tokens().err();
            set_look(None);
            let look_outcome = mission_look_outcome(before_ms);
            let line = last_answer_line();
            if line.is_some() || look_outcome.is_some() || token_stop.is_some() {
                let mut store = Store::load(&path);
                if let Some(m) = store
                    .tasks
                    .iter_mut()
                    .find(|t| t.id == id)
                    .and_then(|t| t.mission.as_mut())
                {
                    if let Some(l) = line {
                        m.note(&l);
                    } else if let Some(ref why) = token_stop {
                        m.note(why);
                    }
                    match look_outcome {
                        Some((stage, proof)) => m.record_look(stage, proof.as_deref()),
                        None if token_stop.is_some() => m.record_look(
                            crate::evidence_labels::Stage::Failed,
                            token_stop.as_deref(),
                        ),
                        None => m.record_look(crate::evidence_labels::Stage::Claimed, None),
                    }
                    let _ = store.save(&path);
                }
            }
        }
    }
}

/// Whether `path` is inside one of `folders` (none listed: anywhere). A `~/`
/// start means the home folder; a path with `..` is never inside.
pub fn folder_allowed(folders: &[String], path: &str) -> bool {
    if folders.is_empty() {
        return true;
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let expand = |p: &str| match p.strip_prefix("~/") {
        Some(rest) => Path::new(&home).join(rest),
        None => PathBuf::from(p),
    };
    let p = expand(path);
    if p.components().any(|c| c == std::path::Component::ParentDir) {
        return false;
    }
    folders.iter().any(|f| p.starts_with(expand(f)))
}

#[derive(Clone, Debug)]
struct LookState {
    id: String,
    steps: u32,
    goal_id: Option<String>,
    egress_path: PathBuf,
    egress_offset: u64,
}

/// The mission whose look is running now, the steps it has taken, and the
/// egress log slice for counting its tokens. One look runs at a time (the loop awaits it).
static LOOK: std::sync::Mutex<Option<LookState>> = std::sync::Mutex::new(None);

fn look_state() -> std::sync::MutexGuard<'static, Option<LookState>> {
    LOOK.lock().unwrap_or_else(|e| e.into_inner())
}

fn egress_path_for(store: &Path) -> PathBuf {
    std::env::var_os("FRIDAY_EGRESS_FILE")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| store.with_file_name("egress.jsonl"))
}

/// Whether panic or private mode is on: standing consent is off at once.
fn consent_revoked() -> bool {
    // Private mode is read live (K10): the marker counts from the moment it is written.
    store_path().with_file_name("panic").exists() || crate::find_launch::private_live()
}

/// Whether the running mission look may use `name` without asking. Checked
/// at every use; when panic or private mode is on the consent is also
/// deleted, so it does not come back when they end.
pub fn consent_active(name: &str) -> bool {
    if !crate::features::on("mission-card") {
        return false;
    }
    let Some(look) = look_state().clone() else {
        return false;
    };
    let path = store_path();
    let mut store = Store::load(&path);
    let revoked = consent_revoked();
    let Some(m) = store
        .tasks
        .iter_mut()
        .find(|t| t.id == look.id)
        .and_then(|t| t.mission.as_mut())
    else {
        return false;
    };
    if revoked && m.consent.take().is_some() {
        let _ = store.save(&path);
        return false;
    }
    m.consent_active(name, chrono::Local::now().timestamp(), revoked)
}

/// A mission look is starting (`None` ends it).
pub(crate) fn set_look(id: Option<&str>) {
    *look_state() = id.map(|i| {
        let egress_path = egress_path_for(&store_path());
        let egress_offset = std::fs::metadata(&egress_path)
            .map(|m| m.len())
            .unwrap_or(0);
        LookState {
            id: i.to_string(),
            steps: 0,
            goal_id: None,
            egress_path,
            egress_offset,
        }
    });
}

/// Attaches the running `GoalRunner` goal id and egress log path to the active
/// mission look (if any), and detaches them when dropped.
pub(crate) struct LookGoalGuard(Option<String>);

impl LookGoalGuard {
    pub(crate) fn attach(goal_id: &str, egress_path: &Path) -> Self {
        let mut guard = look_state();
        let attached = if let Some(look) = guard.as_mut() {
            look.goal_id = Some(goal_id.to_string());
            if look.egress_path != egress_path {
                look.egress_path = egress_path.to_path_buf();
                look.egress_offset = std::fs::metadata(egress_path).map(|m| m.len()).unwrap_or(0);
            }
            Some(goal_id.to_string())
        } else {
            None
        };
        Self(attached)
    }
}

impl Drop for LookGoalGuard {
    fn drop(&mut self) {
        if let Some(goal_id) = self.0.take() {
            let mut guard = look_state();
            if let Some(look) = guard.as_mut() {
                if look.goal_id.as_deref() == Some(goal_id.as_str()) {
                    look.goal_id = None;
                }
            }
        }
    }
}

fn entry_tokens(e: &friday_intelligence::EgressEntry) -> u64 {
    match e.tokens {
        Some(t) => t,
        None if e.outcome == "ok" => (e.text_chars as u64) / 4,
        None => 0,
    }
}

/// Accumulates tokens logged to `egress.jsonl` for the current look (provider
/// count when reported, else `text_chars / 4` on `ok` calls, matching `usage`
/// and `budget`).
fn tokens_from_egress(egress_path: &Path, offset: u64, goal_id: Option<&str>) -> u64 {
    let Ok(bytes) = std::fs::read(egress_path) else {
        return 0;
    };
    let split = usize::try_from(offset)
        .ok()
        .filter(|&o| o <= bytes.len())
        .unwrap_or(0);
    let mut total: u64 = 0;
    if split > 0 && goal_id.is_some() {
        let before = String::from_utf8_lossy(&bytes[..split]);
        for line in before.lines() {
            let Ok(e) = serde_json::from_str::<friday_intelligence::EgressEntry>(line) else {
                continue;
            };
            if e.goal_id.as_deref() == goal_id {
                total = total.saturating_add(entry_tokens(&e));
            }
        }
    }
    let after = String::from_utf8_lossy(&bytes[split..]);
    for line in after.lines() {
        let Ok(e) = serde_json::from_str::<friday_intelligence::EgressEntry>(line) else {
            continue;
        };
        let belongs = match goal_id {
            Some(gid) => e.goal_id.as_deref() == Some(gid) || e.goal_id.is_none(),
            None => true,
        };
        if belongs {
            total = total.saturating_add(entry_tokens(&e));
        }
    }
    total
}

fn active_mission_and_look() -> Option<(Mission, LookState)> {
    if !crate::features::on("mission-card") {
        return None;
    }
    let look = look_state().clone()?;
    let store = Store::load(&store_path());
    let m = store
        .tasks
        .into_iter()
        .find(|t| t.id == look.id)
        .and_then(|t| t.mission)?;
    Some((m, look))
}

fn check_look_tokens(m: &Mission, look: &LookState) -> Result<(), String> {
    let tokens = tokens_from_egress(
        &look.egress_path,
        look.egress_offset,
        look.goal_id.as_deref(),
    );
    if let Err(why) = m.check_tokens(tokens) {
        tracing::info!("[standing] mission {} stopped: {why}", look.id);
        return Err(why);
    }
    Ok(())
}

/// Whether the running mission look is still within its `max_tokens` limit.
/// Always `Ok` outside a mission look, or with `mission-card` off.
pub fn look_tokens() -> Result<(), String> {
    let Some((m, look)) = active_mission_and_look() else {
        return Ok(());
    };
    check_look_tokens(&m, &look)
}

/// Called before each step of a mission's look (and with the file's path
/// before it is read or written): `Err` says which limit stopped it. Always
/// `Ok` outside a mission look, or with the switch off.
pub fn look_step(path: Option<&str>, count: bool) -> Result<(), String> {
    let Some((m, look)) = active_mission_and_look() else {
        return Ok(());
    };
    if let Err(why) = m.check_step(look.steps, path) {
        tracing::info!("[standing] mission {} stopped: {why}", look.id);
        return Err(why);
    }
    check_look_tokens(&m, &look)?;
    if count {
        if let Some(s) = look_state().as_mut() {
            s.steps += 1;
        }
    }
    Ok(())
}

/// Whether the running look has used four fifths of its mission's step
/// limit (the confidence gate's "late" doubt). False outside a look and with
/// no limit.
pub fn look_late() -> bool {
    let Some((m, look)) = active_mission_and_look() else {
        return false;
    };
    m.max_steps
        .filter(|n| *n > 0)
        .is_some_and(|max| look.steps.saturating_mul(5) >= max.saturating_mul(4))
}

/// What a mission asks each time it looks: the goal, what it noted before,
/// and what to do now. It still runs as a standing task: only what can be
/// undone, nothing that spends, sends, deletes or installs.
pub fn mission_prompt(task: &Task) -> String {
    let notes = task
        .mission
        .as_ref()
        .map(|m| m.notes.clone())
        .unwrap_or_default();
    let before = if notes.is_empty() {
        "Nothing yet: this is the first look.".to_string()
    } else {
        notes
            .iter()
            .map(|n| format!("- {n}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let told = task
        .mission
        .as_ref()
        .filter(|m| !m.steer.is_empty())
        .map(|m| {
            let lines: Vec<String> = m.steer.iter().map(|n| format!("- {n}")).collect();
            format!(
                "What the person has told you about it since (follow these, newest last):\n{}\n",
                lines.join("\n")
            )
        })
        .unwrap_or_default();
    let parked = task
        .mission
        .as_ref()
        .filter(|m| !m.waits.is_empty())
        .map(|m| {
            let lines: Vec<String> = m.waits.iter().map(|w| format!("- {}", w.describe(chrono::Local::now().timestamp()))).collect();
            format!(
                "These steps are parked until what they need is there; do not do them or work around the wait, carry on with the others:\n{}\n",
                lines.join("\n")
            )
        })
        .unwrap_or_default();
    format!(
        "This is a mission FRIDAY keeps working on over days: {}\nWhat was noted on earlier looks:\n{before}\n{told}{parked}Look at where things stand now and do the next useful step, only what can be undone. If nothing is needed, say so. Answer in one or two plain sentences: what you did or found.",
        task.goal
    )
}

fn last_goal_completed_ms() -> Option<u64> {
    let text = std::fs::read_to_string(crate::shell_state::ShellState::default_path()).ok()?;
    let st: crate::shell_state::ShellState = serde_json::from_str(&text).ok()?;
    st.last_goal.and_then(|g| g.completed_ms)
}

fn mission_look_outcome(
    before_ms: Option<u64>,
) -> Option<(crate::evidence_labels::Stage, Option<String>)> {
    use crate::evidence_labels::Stage;
    let text = std::fs::read_to_string(crate::shell_state::ShellState::default_path()).ok()?;
    let st: crate::shell_state::ShellState = serde_json::from_str(&text).ok()?;
    let g = st.last_goal?;
    if g.completed_ms == before_ms {
        return None;
    }
    match g.outcome.as_deref() {
        Some("failed") | Some("recoverable") => Some((Stage::Failed, g.error)),
        Some("completed") => {
            if let Some(proof) = g
                .evidence
                .as_deref()
                .and_then(|e| e.strip_prefix("checked: "))
            {
                Some((Stage::Checked, Some(proof.to_string())))
            } else {
                Some((Stage::Claimed, None))
            }
        }
        _ => None,
    }
}

/// The first lines of FRIDAY's last answer, for a mission's note.
fn last_answer_line() -> Option<String> {
    let dir = crate::shell_state::ShellState::default_path();
    let text = std::fs::read_to_string(dir.with_file_name("last-answer.md")).ok()?;
    let line: String = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("via "))
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    (!line.is_empty()).then_some(line)
}

/// Ends a mission whose time has come: stops it, and says how it went.
fn finish_mission(path: &Path, id: &str) {
    let mut store = Store::load(path);
    let Some(task) = store.tasks.iter_mut().find(|t| t.id == id) else {
        return;
    };
    task.paused = true;
    let goal = task.goal.clone();
    let status_line = task
        .mission
        .as_ref()
        .filter(|_| crate::evidence_labels::enabled())
        .map(|m| format!("{}\n", m.status_label(task.runs)))
        .unwrap_or_default();
    let notes = task
        .mission
        .as_ref()
        .map(|m| m.notes.join(" "))
        .unwrap_or_default();
    let _ = store.save(path);
    // The active mode's policy (switch: modes) may hold the notice for the brief.
    let told = path.parent().is_none_or(|dir| {
        crate::attention::admit(
            dir,
            crate::attention::Kind::Agent,
            chrono::Local::now().timestamp(),
        )
    });
    if told && cfg!(target_os = "linux") {
        let short: String = notes
            .chars()
            .rev()
            .take(300)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        crate::notify::send(
            &["--app-name=FRIDAY", "--"],
            "Mission finished",
            &format!("{goal}\n{status_line}{short}\nfriday mission notes {id}"),
        );
    }
}

/// "90m", "3h", "7d" or "2w" in seconds.
pub fn parse_span(s: &str) -> Option<i64> {
    let s = s.trim();
    let (n, unit) = s.split_at(s.len().checked_sub(1)?);
    let n: i64 = n.parse().ok().filter(|n| *n > 0)?;
    let secs = match unit {
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        "w" => 7 * 86_400,
        _ => return None,
    };
    n.checked_mul(secs)
}

/// When a mission ends: a span from now ("7d") or a date ("2026-12-08",
/// the end of that day, local time).
pub fn parse_until(s: &str, now: i64) -> Option<i64> {
    if let Some(span) = parse_span(s) {
        return Some(now + span);
    }
    let date = chrono::NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok()?;
    Local
        .from_local_datetime(&date.and_hms_opt(23, 59, 59)?)
        .single()
        .map(|d| d.timestamp())
}

/// The list for `friday mission`.
pub fn mission_report(store: &Store, now: i64) -> String {
    mission_report_with(store, now, crate::evidence_labels::enabled())
}

pub(crate) fn mission_report_with(store: &Store, now: i64, evidence: bool) -> String {
    let missions: Vec<&Task> = store.tasks.iter().filter(|t| t.mission.is_some()).collect();
    if missions.is_empty() {
        return "No missions. Start one: friday mission \"keep the build green\" --until 7d".into();
    }
    missions
        .iter()
        .map(|t| {
            let m = t.mission.as_ref().expect("filtered");
            let ends = match m.until {
                Some(u) if u > now => format!("ends in {}", human_span(u - now)),
                Some(_) => "ended".to_string(),
                None => "until you say done".to_string(),
            };
            let state = if t.paused { "paused" } else { "active" };
            let status = if evidence {
                format!("; {}", m.status_label_with(t.runs, true))
            } else {
                String::new()
            };
            let head = format!(
                "{}  {}  ({}, {}, {} look(s), {} note(s){status})",
                t.id,
                t.goal,
                state,
                ends,
                t.runs,
                m.notes.len()
            );
            m.waits
                .iter()
                .fold(head, |acc, w| format!("{acc}\n    {}", w.describe(now)))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn human_span(secs: i64) -> String {
    if secs >= 86_400 {
        format!("{} day(s)", secs / 86_400)
    } else if secs >= 3600 {
        format!("{} hour(s)", secs / 3600)
    } else {
        format!("{} min", (secs / 60).max(1))
    }
}

/// A standing task made in one click (`friday tasks recipes`, Settings):
/// each asks for something FRIDAY already does.
pub struct Recipe {
    pub id: &'static str,
    pub what: &'static str,
    pub goal: &'static str,
    pub trigger: Trigger,
}

pub const RECIPES: [Recipe; 5] = [
    Recipe {
        id: "morning-brief",
        what: "Weekday mornings at 9: what you missed (agents, tasks, reminders)",
        goal: "what did I miss?",
        trigger: Trigger::Daily {
            hour: 9,
            minute: 0,
            weekdays_only: true,
        },
    },
    Recipe {
        id: "weather",
        what: "Every morning at 7:30: today's weather",
        goal: "what's the weather today?",
        trigger: Trigger::Daily {
            hour: 7,
            minute: 30,
            weekdays_only: false,
        },
    },
    Recipe {
        id: "plug-in",
        what: "When the battery is under 20%: a reminder to plug in",
        goal: "tell me the battery is low and to plug in the charger",
        trigger: Trigger::BatteryBelow { percent: 20 },
    },
    Recipe {
        id: "health-check",
        what: "Once a week: how the computer is doing (disk, memory, updates)",
        goal: "how is my computer doing?",
        trigger: Trigger::Every {
            minutes: 7 * 24 * 60,
        },
    },
    Recipe {
        id: "tech-news",
        what: "Every evening at 6: the day's top tech news",
        goal: "what's the top tech news today?",
        trigger: Trigger::Daily {
            hour: 18,
            minute: 0,
            weekdays_only: false,
        },
    },
];

/// Adds the recipe `id` to the store at `path`; the plain answer.
pub fn add_recipe(path: &Path, id: &str, now: i64) -> Result<String, String> {
    let r = RECIPES.iter().find(|r| r.id == id).ok_or_else(|| {
        let ids: Vec<&str> = RECIPES.iter().map(|r| r.id).collect();
        format!("there's no recipe {id}; there are: {}", ids.join(", "))
    })?;
    let mut store = Store::load(path);
    if store
        .tasks
        .iter()
        .any(|t| t.goal == r.goal && t.trigger == r.trigger)
    {
        return Ok(format!("Already set up: {}.", r.what));
    }
    let added = store.add(r.goal, r.trigger.clone(), now)?.id.clone();
    store
        .save(path)
        .map_err(|e| format!("couldn't save {}: {e}", path.display()))?;
    Ok(format!("Added {added}: {}.", r.what))
}

/// The capability the planner routes "every morning ..." goals to.
pub const CAPABILITY: &str = "standing.tasks";

/// Whether this machine can run standing tasks: Linux with the `friday` CLI
/// or Windows with the tray (which run them), and the owner hasn't turned
/// them off (`FRIDAY_STANDING_TASKS=0`).
pub fn enabled() -> bool {
    (cfg!(target_os = "linux") || cfg!(windows))
        && std::env::var("FRIDAY_STANDING_TASKS")
            .map(|v| v != "0")
            .unwrap_or(true)
}

const MODEL_TIMEOUT: Duration = Duration::from_secs(45);

const GUIDE: &str = r#"Turn the person's request into a standing task: something FRIDAY does again and again on a schedule, or once at a time (a reminder).
Reply with ONLY one JSON object, nothing else:
  {"op": "add", "goal": "<what to do, as a short instruction, without the schedule>", "when": <trigger>}
  {"op": "list"}                      the person asked what standing tasks they have
  {"op": "none", "say": "<why not>"}  the request is not a standing task
A trigger is one of:
  {"kind": "daily", "hour": 8, "minute": 0}                       every day at that local time (24-hour); add "weekdays_only": true for Monday to Friday
  {"kind": "every", "minutes": 90}                                 repeat every so many minutes (at least 5)
  {"kind": "battery_below", "percent": 20}                         once each time the battery falls under that level while unplugged
  {"kind": "at", "hour": 12, "minute": 57}                         once, at the next such local time (24-hour); add "days": 1 for tomorrow
  {"kind": "in", "minutes": 20}                                    once, that many minutes from now
  {"kind": "download_done"}                                        each time a download finishes
  {"kind": "file_changed", "path": "/home/me/notes.txt"}           each time that file changes (its full path; ~/ for the home folder)
  {"kind": "app_opens", "app": "firefox"}                          each time that program starts (its program name)
For a reminder the goal is what to say, like "say: Time to dance." ("remind me at 1 to dance").
"morning" is 8:00, "noon" 12:00, "evening" 18:00, "night" 21:00 unless a time is given.
The goal must not mention the schedule: "every morning tell me the weather" -> goal "tell me the weather"."#;

fn first_json(reply: &str) -> Option<serde_json::Value> {
    let start = reply.find('{')?;
    let end = reply.rfind('}')?;
    serde_json::from_str(reply.get(start..=end)?).ok()
}

/// Creates and lists standing tasks. Making one is the person's own explicit
/// request, so it needs no extra confirmation; what it later does runs under
/// the usual consent classes.
pub struct StandingTool {
    model: std::sync::Arc<dyn friday_investigation::LlmStrategyClient>,
    path: PathBuf,
    /// Asks first when the goal carries quoted text (see `ConfirmationGate::quoted`).
    gate: Option<std::sync::Arc<std::sync::Mutex<crate::goal_runner::ConfirmationGate>>>,
}

impl StandingTool {
    pub fn new(
        model: std::sync::Arc<dyn friday_investigation::LlmStrategyClient>,
        path: PathBuf,
    ) -> Self {
        Self {
            model,
            path,
            gate: None,
        }
    }

    /// Asks first, through the goal's confirmation gate, when the goal
    /// carries quoted text: a page or selection could plant a task that runs
    /// unattended later.
    pub(crate) fn with_gate(
        mut self,
        gate: std::sync::Arc<std::sync::Mutex<crate::goal_runner::ConfirmationGate>>,
    ) -> Self {
        self.gate = Some(gate);
        self
    }
}

fn describe_all(store: &Store) -> String {
    if store.tasks.is_empty() {
        return "No standing tasks yet. Ask for one, like \"every morning at 8 tell me the weather\".".into();
    }
    store
        .tasks
        .iter()
        .map(|t| {
            format!(
                "{} {} · {}{}",
                t.id,
                t.trigger.describe(),
                t.goal,
                if t.paused { " (paused)" } else { "" }
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[async_trait]
impl friday_goal_execution::Tool for StandingTool {
    fn name(&self) -> &str {
        "standing"
    }

    fn description(&self) -> &str {
        "Creates and lists standing tasks that run on a schedule, a battery level, or a local event: a download finishing, a file changing, an app opening (standing.tasks)"
    }

    fn capabilities(&self) -> Vec<friday_goal_execution::Capability> {
        vec![friday_goal_execution::Capability::Custom(CAPABILITY.into())]
    }

    /// What a failure proves (K7): everything before the task is saved (the model, a
    /// refusal, a task that could not be made) ran nothing, so it is `pre_dispatch`; a task
    /// that could not be saved says `dispatched` itself, and a second try could add it twice.
    async fn execute(
        &self,
        action: &friday_goal_execution::Action,
        ctx: &friday_goal_execution::ExecutionContext,
    ) -> friday_goal_execution::ToolResult {
        let mut result = self.go(action, ctx).await;
        if !result.success {
            result.tag_dispatch(friday_goal_execution::DispatchClass::PreDispatch);
        }
        result
    }

    fn dispatch_class(
        &self,
        _action: &friday_goal_execution::Action,
    ) -> Option<friday_goal_execution::DispatchClass> {
        Some(friday_goal_execution::DispatchClass::Dispatched)
    }
}

impl StandingTool {
    async fn go(
        &self,
        action: &friday_goal_execution::Action,
        _ctx: &friday_goal_execution::ExecutionContext,
    ) -> friday_goal_execution::ToolResult {
        use friday_goal_execution::{DispatchClass, ToolResult};
        let goal = friday_goal_execution::planning::goal_segment(&action.instruction)
            .trim()
            .to_string();
        if let Some(gate) = &self.gate {
            if let Err(err) = gate.lock().unwrap().check_if_quoted("standing", &goal) {
                return err;
            }
        }
        let prompt = format!("{GUIDE}\n\nThe person's request: {goal}\n\nYour reply (JSON only):");
        let reply =
            match tokio::time::timeout(MODEL_TIMEOUT, self.model.complete_json(&prompt)).await {
                Ok(Ok(r)) => r,
                Ok(Err(e)) => {
                    tracing::warn!("couldn't ask the model: {e}");
                    return ToolResult::error(crate::failures::plain_model_error(&e.to_string()));
                }
                Err(_) => {
                    return ToolResult::error("the model took too long to understand the request")
                }
            };
        let Some(choice) = first_json(&reply) else {
            return ToolResult::error("couldn't tell what schedule was meant");
        };
        match choice.get("op").and_then(serde_json::Value::as_str) {
            Some("list") => ToolResult::success(describe_all(&Store::load(&self.path))),
            Some("add") => {
                let what = choice
                    .get("goal")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                let now = chrono::Utc::now().timestamp();
                let Some(trigger) = choice
                    .get("when")
                    .cloned()
                    .map(|w| resolve_once(w, Local::now().naive_local(), now))
                    .and_then(|w| serde_json::from_value::<Trigger>(w).ok())
                else {
                    return ToolResult::error(
                        "couldn't tell when that should run; say a time, an interval or a battery level",
                    );
                };
                if matches!(trigger, Trigger::CheckFails { .. }) {
                    return ToolResult::error(
                        "a check that runs a command has to be set up by the person: friday guard",
                    );
                }
                if matches!(trigger, Trigger::PageChanges { .. }) {
                    return ToolResult::error(
                        "watching a web page has to be set up by the person: friday watch",
                    );
                }
                let mut store = Store::load(&self.path);
                let made = match store.add(what, trigger, now) {
                    Ok(t) => format!("{}: {} · {}", t.id, t.trigger.describe(), t.goal),
                    Err(e) => return ToolResult::error(e),
                };
                if let Err(e) = store.save(&self.path) {
                    return ToolResult::error(format!("couldn't save the task: {e}"))
                        .with_dispatch(DispatchClass::Dispatched);
                }
                let manage = if cfg!(windows) {
                    "in FRIDAY's Settings, under Tasks"
                } else {
                    "with: friday tasks"
                };
                ToolResult::success(format!(
                    "Done. Standing task {made}\nSee, pause or delete your tasks {manage}"
                ))
            }
            _ => {
                let say = choice
                    .get("say")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                ToolResult::error(if say.is_empty() {
                    "That is not a standing task.".to_string()
                } else {
                    say.chars().take(300).collect()
                })
            }
        }
    }
}

#[cfg(test)]
pub(crate) static TEST_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
pub(crate) struct TestStateEnv {
    _lock: std::sync::MutexGuard<'static, ()>,
    dir: PathBuf,
    prev_state: Option<std::ffi::OsString>,
    prev_egress: Option<std::ffi::OsString>,
    prev_features_off: Option<std::ffi::OsString>,
}

#[cfg(test)]
impl TestStateEnv {
    pub(crate) fn new(prefix: &str) -> Self {
        let lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let prev_state = std::env::var_os("FRIDAY_STATE_FILE");
        let prev_egress = std::env::var_os("FRIDAY_EGRESS_FILE");
        let prev_features_off = std::env::var_os("FRIDAY_FEATURES_OFF");
        std::env::set_var("FRIDAY_STATE_FILE", dir.join("state.json"));
        std::env::remove_var("FRIDAY_EGRESS_FILE");
        std::env::remove_var("FRIDAY_FEATURES_OFF");
        Self {
            _lock: lock,
            dir,
            prev_state,
            prev_egress,
            prev_features_off,
        }
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }
}

#[cfg(test)]
impl Drop for TestStateEnv {
    fn drop(&mut self) {
        set_look(None);
        match &self.prev_state {
            Some(v) => std::env::set_var("FRIDAY_STATE_FILE", v),
            None => std::env::remove_var("FRIDAY_STATE_FILE"),
        }
        match &self.prev_egress {
            Some(v) => std::env::set_var("FRIDAY_EGRESS_FILE", v),
            None => std::env::remove_var("FRIDAY_EGRESS_FILE"),
        }
        match &self.prev_features_off {
            Some(v) => std::env::set_var("FRIDAY_FEATURES_OFF", v),
            None => std::env::remove_var("FRIDAY_FEATURES_OFF"),
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
mod tests;
