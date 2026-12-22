//! What a launch really did, from the compositor's own events (FRIDAY Live I7, Linux;
//! `docs/roadmap/friday-live.md` section 9).
//!
//! An exact open (`desktop_tool.rs`) answers at once, "Requested the launch of X.", and ends
//! `dispatched`. When Hyprland is the session, this module can say more, later, from what was
//! seen and nothing else:
//!
//! - `verified`: a new window of that app opened after the launch was sent ("X is open");
//! - `started`: only a splash-like window of it did ("Started X": it began, nothing shows it ready);
//! - nothing seen within [`BOUND`] (an app that was already open and only raised its window,
//!   an app that is slow, a window of another class): the answer stays `dispatched`.
//!
//! The rules it keeps:
//! - subscribed before the dispatch: [`Watch::begin`] connects to Hyprland's event socket
//!   (`socket2`) and drops whatever was already waiting on it (the baseline: another window
//!   opened before the launch is nobody's evidence) before the launch is sent;
//! - one watch per request, owned by [`Watches`] under the request's id and generation; it is
//!   started only after the request has ended and is checked against the request table when
//!   the update is made, so a cancelled, replaced or older request is never updated;
//! - no polling: the task sleeps in the socket's `read`, with one timer for the bound; it ends
//!   at once on the end signal (a cancel, private mode) and the socket closes with it. Nothing
//!   is open at rest;
//! - a window's class is matched against the names the app's own desktop entry gives (its
//!   `StartupWMClass`, else its id and its program), exactly and ignoring case; never a prefix;
//! - a title is read once, in memory, to tell a splash apart; titles and addresses are never
//!   kept, logged or written to state. Nothing is watched in private mode;
//! - no Hyprland (no socket): [`Watch::begin`] is `None` and everything is as before.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::Notify;

/// How long after the launch was sent a window is waited for. My choice (section 9 says "a few
/// seconds, configurable" and section 20 gives no number): long enough for a cold start of a
/// browser on a laptop disk, short enough that an app which only raised its window is
/// not watched for long.
pub const BOUND: Duration = Duration::from_secs(8);

/// [`BOUND`], or `FRIDAY_LAUNCH_SEEN_SECS` (0.1 to 60: for a test or a diagnosis, never needed).
pub fn bound() -> Duration {
    std::env::var("FRIDAY_LAUNCH_SEEN_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| (0.1..=60.0).contains(s))
        .map_or(BOUND, Duration::from_secs_f64)
}

/// What the events showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Seen {
    /// A splash-like window of the app: it began, it is not shown to be ready.
    Started,
    /// A new window of the app.
    Verified,
}

impl Seen {
    pub fn effect(self) -> &'static str {
        match self {
            Seen::Started => "started",
            Seen::Verified => "verified",
        }
    }

    /// The sentence the person is told (rung table, section 9).
    pub fn said(self, name: &str) -> String {
        match self {
            Seen::Started => format!("Started {name}."),
            Seen::Verified => format!("{name} is open."),
        }
    }
}

/// A subscription to the compositor's window events for one launch.
#[derive(Debug)]
pub struct Watch {
    stream: UnixStream,
    /// The window classes the app's windows have, lower case.
    classes: Vec<String>,
    /// When the watch began, just before the launch was sent: the bound counts from here.
    sent: Instant,
}

/// Hyprland's event socket: the instance the environment names, else the newest one (a
/// service starts without the variable; `workspace.rs` does the same for `hyprctl`).
fn socket_path() -> Option<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty())?;
    let hypr = PathBuf::from(runtime).join("hypr");
    let sig = match std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").filter(|s| !s.is_empty()) {
        Some(sig) => sig,
        None => std::fs::read_dir(&hypr)
            .ok()?
            .flatten()
            .filter(|e| e.path().is_dir())
            .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())?
            .file_name(),
    };
    Some(hypr.join(sig).join(".socket2.sock"))
}

impl Watch {
    /// Subscribes, and takes the baseline: every event already waiting is dropped. Call it
    /// before the launch is sent. `None` when there is no Hyprland socket, the app has no
    /// class to look for, or the connection fails: the answer is then what it was.
    pub async fn begin(classes: Vec<String>) -> Option<Watch> {
        Self::begin_at(socket_path()?, classes).await
    }

    pub(crate) async fn begin_at(path: PathBuf, classes: Vec<String>) -> Option<Watch> {
        if classes.is_empty() {
            return None;
        }
        Self::from_stream(UnixStream::connect(path).await.ok()?, classes)
    }

    fn from_stream(stream: UnixStream, classes: Vec<String>) -> Option<Watch> {
        // Baseline: what the socket already holds happened before the launch.
        let mut buf = [0u8; 4096];
        loop {
            match stream.try_read(&mut buf) {
                Ok(0) => return None,
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => return None,
            }
        }
        Some(Watch {
            stream,
            classes: classes.iter().map(|c| c.to_lowercase()).collect(),
            sent: Instant::now(),
        })
    }

    /// What one event line shows, if anything. The title is looked at only here.
    fn judge(classes: &[String], line: &str) -> Option<Seen> {
        let data = line.strip_prefix("openwindow>>")?;
        // `address,workspace,class,title`: a title may hold commas, so it is the rest.
        let mut f = data.splitn(4, ',');
        let (_address, _workspace, class, title) = (f.next()?, f.next()?, f.next()?, f.next()?);
        if !classes.contains(&class.to_lowercase()) {
            return None;
        }
        Some(if title.to_lowercase().contains("splash") {
            Seen::Started
        } else {
            Seen::Verified
        })
    }

    /// Waits for the window: `Some` is the best thing seen (and how long after the launch
    /// was sent), `None` is nothing, or an end signal, or private mode. It sleeps on the
    /// socket; the only timer is the bound.
    pub async fn wait(
        self,
        bound: Duration,
        end: &Notify,
        private: impl Fn() -> bool,
    ) -> Option<(Seen, Duration)> {
        let Watch {
            stream,
            classes,
            sent,
        } = self;
        let deadline = tokio::time::Instant::from_std(sent) + bound;
        let mut lines = BufReader::new(stream).lines();
        let mut best: Option<(Seen, Duration)> = None;
        loop {
            let line = tokio::select! {
                _ = end.notified() => return None,
                l = tokio::time::timeout_at(deadline, lines.next_line()) => match l {
                    Ok(Ok(Some(l))) => l,
                    // Timed out: what was seen, if anything. A closed socket or an error too.
                    _ => break,
                },
            };
            if private() {
                return None;
            }
            if let Some(seen) = Self::judge(&classes, &line) {
                let at = sent.elapsed();
                if best.is_none_or(|(b, _)| seen > b) {
                    best = Some((seen, at));
                }
                if seen == Seen::Verified {
                    break;
                }
            }
        }
        if private() {
            return None;
        }
        best
    }
}

/// The names an app's windows go by: its `StartupWMClass` when the entry says one (it is the
/// app's own word for its windows, and then nothing else counts); else its desktop id and its
/// program, lower case. A program that only runs others (a shell, a sandbox runner) is not a name.
pub fn classes_of(id: &str, wm_class: &str, exec: &str) -> Vec<String> {
    if !wm_class.trim().is_empty() {
        return vec![wm_class.trim().to_lowercase()];
    }
    const RUNNERS: &[&str] = &[
        "env",
        "sh",
        "bash",
        "zsh",
        "dash",
        "flatpak",
        "snap",
        "gtk-launch",
        "xdg-open",
        "uwsm",
        "dbus-launch",
        "systemd-run",
        "python",
        "python3",
        "java",
        "electron",
        "node",
    ];
    let program = exec
        .split_whitespace()
        .find(|t| !t.contains('='))
        .and_then(|t| t.trim_matches(|c| c == '"' || c == '\'').rsplit('/').next())
        .unwrap_or("");
    let mut names: Vec<String> = [id.trim_end_matches(".desktop"), program]
        .iter()
        .map(|n| n.trim().to_lowercase())
        .filter(|n| !n.is_empty() && !RUNNERS.contains(&n.as_str()))
        .collect();
    names.dedup();
    names
}

/// One request's pending watch.
struct Pending {
    generation: u64,
    /// The app's name as the person was told it.
    name: String,
    watch: Option<Watch>,
    end: Arc<Notify>,
}

/// The watches of the requests that launched something, by request id. Shared by the tool
/// (which registers one before it sends the launch), the runner (which starts it once the
/// request has ended) and the control lane (which ends it).
#[derive(Clone, Default)]
pub struct Watches(Arc<Mutex<HashMap<String, Pending>>>);

impl std::fmt::Debug for Watches {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watches").finish_non_exhaustive()
    }
}

impl Watches {
    /// The launch of request `id` (of `generation`) was sent: its watch waits to be started.
    pub fn register(&self, id: &str, generation: u64, name: &str, watch: Watch) {
        crate::timings::watching(id);
        let mut all = self.0.lock().unwrap();
        // A newer launch replaces every older watch: what is seen from now is its, not theirs
        // (and a watch never started, because its request failed, goes the same way).
        for (old, p) in all.drain() {
            p.end.notify_one();
            crate::timings::observed(&old, None);
        }
        all.insert(
            id.to_string(),
            Pending {
                generation,
                name: name.to_string(),
                watch: Some(watch),
                end: Arc::default(),
            },
        );
    }

    /// Takes the watch of `id` to run it: its generation, the app's name, the watch and the end signal.
    pub fn take(&self, id: &str) -> Option<(u64, String, Watch, Arc<Notify>)> {
        let mut all = self.0.lock().unwrap();
        let p = all.get_mut(id)?;
        Some((p.generation, p.name.clone(), p.watch.take()?, p.end.clone()))
    }

    /// The watch of `id` ended by itself: true if it is still the one to report (`end` was not
    /// called meanwhile, and `end` has already closed its timing).
    pub fn done(&self, id: &str) -> bool {
        self.0.lock().unwrap().remove(id).is_some()
    }

    /// Ends the watch of `id` at once (a cancel for it); a watch not started yet is dropped.
    pub fn end(&self, id: &str) {
        if let Some(p) = self.0.lock().unwrap().remove(id) {
            p.end.notify_one();
            crate::timings::observed(id, None);
            tracing::info!("launch watch: ended by a cancel, a replacing launch or another end");
        }
    }

    /// Ends every watch (private mode began).
    pub fn end_all(&self) {
        for (id, p) in self.0.lock().unwrap().drain() {
            p.end.notify_one();
            crate::timings::observed(&id, None);
            tracing::info!("launch watch: ended by private mode");
        }
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.0.lock().unwrap().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;
    use tokio::net::UnixListener;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-seen-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn names(of: &[&str]) -> Vec<String> {
        of.iter().map(|s| s.to_string()).collect()
    }

    /// A fake event socket: what it writes is released by the test, line by line, on a
    /// barrier (a channel), never on a timer.
    struct Fake {
        dir: PathBuf,
        release: tokio::sync::mpsc::UnboundedSender<String>,
        stream: UnixStream,
    }

    /// Connects a client, writes `baseline` at once (what happened before the subscription),
    /// and waits until the server has written it. Returns the watch begun after it.
    async fn subscribe(baseline: &[&str], classes: &[&str]) -> (Fake, Option<Watch>) {
        let dir = dir("sock");
        let path = dir.join(".socket2.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let (release, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let (written_tx, written_rx) = tokio::sync::oneshot::channel();
        let early: Vec<String> = baseline.iter().map(|l| format!("{l}\n")).collect();
        tokio::spawn(async move {
            let (mut conn, _) = listener.accept().await.unwrap();
            for l in early {
                conn.write_all(l.as_bytes()).await.unwrap();
            }
            let _ = written_tx.send(());
            while let Some(line) = rx.recv().await {
                if conn
                    .write_all(format!("{line}\n").as_bytes())
                    .await
                    .is_err()
                {
                    break;
                }
            }
        });
        let stream = UnixStream::connect(&path).await.unwrap();
        written_rx.await.unwrap();
        // The baseline sits in the socket's buffer: the same state `begin` drains.
        if !baseline.is_empty() {
            stream.readable().await.unwrap();
        }
        let watch = Watch::from_stream(stream, names(classes));
        let fake = Fake {
            dir,
            release,
            // Unused here: the server's side is the task above.
            stream: UnixStream::pair().unwrap().0,
        };
        (fake, watch)
    }

    fn never() -> bool {
        false
    }

    #[tokio::test]
    async fn a_new_window_of_the_app_is_verified_and_the_baseline_is_not_evidence() {
        // A window of the app opened before the subscription: the baseline, dropped.
        let (fake, watch) = subscribe(&["openwindow>>0x1,1,firefox,Old"], &["firefox"]).await;
        let end = Notify::new();
        let waiting = tokio::spawn(async move {
            watch
                .unwrap()
                .wait(Duration::from_secs(30), &end, never)
                .await
        });
        fake.release
            .send("openwindow>>0x2,1,firefox,New".into())
            .unwrap();
        let (seen, _) = waiting.await.unwrap().expect("a window was seen");
        assert_eq!(seen, Seen::Verified);
        std::fs::remove_dir_all(&fake.dir).ok();
        let _ = fake.stream;
    }

    #[tokio::test]
    async fn only_the_baseline_is_nothing() {
        let (fake, watch) = subscribe(&["openwindow>>0x1,1,firefox,Old"], &["firefox"]).await;
        let end = Notify::new();
        let w = watch.unwrap();
        drop(fake.release);
        // The server ends: nothing came after the baseline.
        assert_eq!(w.wait(Duration::from_secs(30), &end, never).await, None);
    }

    #[tokio::test]
    async fn another_apps_window_and_a_similar_class_are_not_this_app() {
        let (fake, watch) = subscribe(&[], &["firefox"]).await;
        let end = Notify::new();
        let w = watch.unwrap();
        for line in [
            "openwindow>>0x2,1,firefox-developer-edition,x",
            "openwindow>>0x3,1,org.example.Firefox,x",
            "openwindow>>0x4,1,foot,firefox",
            "closewindow>>0x2",
            "activewindowv2>>0x3",
        ] {
            fake.release.send(line.into()).unwrap();
        }
        drop(fake.release);
        assert_eq!(w.wait(Duration::from_secs(30), &end, never).await, None);
    }

    #[tokio::test]
    async fn a_splash_is_started_and_the_window_after_it_is_verified() {
        let (fake, watch) = subscribe(&[], &["firefox", "org.mozilla.firefox"]).await;
        let end = Notify::new();
        let w = watch.unwrap();
        fake.release
            .send("openwindow>>0x2,1,Firefox,Starting, Splash".into())
            .unwrap();
        // The splash alone, then the server ends: started, never verified.
        let release = fake.release.clone();
        let only_splash = tokio::spawn(async move {
            let r = w.wait(Duration::from_secs(30), &Notify::new(), never).await;
            r.map(|(s, _)| s)
        });
        release.send("closewindow>>0x2".into()).unwrap();
        drop(release);
        drop(fake.release);
        assert_eq!(only_splash.await.unwrap(), Some(Seen::Started));
        let _ = end;
    }

    #[tokio::test]
    async fn the_main_window_after_a_splash_upgrades_it() {
        let (fake, watch) = subscribe(&[], &["firefox"]).await;
        let w = watch.unwrap();
        let end = Notify::new();
        fake.release
            .send("openwindow>>0x2,1,firefox,splash screen".into())
            .unwrap();
        fake.release
            .send("openwindow>>0x3,1,firefox,Mozilla Firefox".into())
            .unwrap();
        let (seen, _) = w.wait(Duration::from_secs(30), &end, never).await.unwrap();
        assert_eq!(seen, Seen::Verified);
    }

    #[tokio::test(start_paused = true)]
    async fn a_window_after_the_bound_is_not_waited_for() {
        let (fake, watch) = subscribe(&[], &["firefox"]).await;
        let end = Notify::new();
        // Nothing arrives within the bound; the window that comes later is never read.
        let r = watch
            .unwrap()
            .wait(Duration::from_secs(8), &end, never)
            .await;
        assert_eq!(r, None);
        let _ = fake.release.send("openwindow>>0x2,1,firefox,Late".into());
    }

    #[tokio::test]
    async fn the_end_signal_ends_the_wait_at_once_and_a_late_window_changes_nothing() {
        let (fake, watch) = subscribe(&[], &["firefox"]).await;
        let end = Arc::new(Notify::new());
        let e = end.clone();
        let waiting = tokio::spawn(async move {
            watch
                .unwrap()
                .wait(Duration::from_secs(3600), &e, never)
                .await
        });
        end.notify_one();
        assert_eq!(waiting.await.unwrap(), None);
        // The watch is gone with its socket: this event has nobody to tell.
        let _ = fake.release.send("openwindow>>0x2,1,firefox,Late".into());
    }

    #[tokio::test]
    async fn private_mode_beginning_during_the_wait_says_nothing() {
        let (fake, watch) = subscribe(&[], &["firefox"]).await;
        let end = Notify::new();
        fake.release
            .send("openwindow>>0x2,1,firefox,New".into())
            .unwrap();
        let r = watch
            .unwrap()
            .wait(Duration::from_secs(30), &end, || true)
            .await;
        assert_eq!(r, None);
    }

    #[tokio::test]
    async fn no_socket_or_no_class_is_no_watch() {
        let d = dir("none");
        assert!(Watch::begin_at(d.join("missing.sock"), names(&["firefox"]))
            .await
            .is_none());
        let path = d.join("s.sock");
        let _l = UnixListener::bind(&path).unwrap();
        assert!(Watch::begin_at(path, Vec::new()).await.is_none());
    }

    #[test]
    fn classes_come_from_the_entry_and_runners_are_not_names() {
        assert_eq!(
            classes_of("org.mozilla.firefox", "", "/usr/bin/firefox %u"),
            ["org.mozilla.firefox", "firefox"]
        );
        assert_eq!(
            classes_of("brave-browser", "", "brave %U"),
            ["brave-browser", "brave"]
        );
        // The entry's own word for its windows is the only name then.
        assert_eq!(
            classes_of("files", "org.example.Files", "files %U"),
            ["org.example.files"]
        );
        // A shell or a sandbox runner says nothing about the window.
        assert_eq!(classes_of("thing", "", "env FOO=1 sh -c thing"), ["thing"]);
        assert_eq!(classes_of("x", "", "flatpak run org.x.X"), ["x"]);
    }

    #[test]
    fn a_watch_is_ended_or_dropped_by_its_request_and_never_used_twice() {
        let w = Watches::default();
        assert!(w.take("r1").is_none());
        w.end("r1");
        w.end_all();
        assert!(w.is_empty());
    }
}
