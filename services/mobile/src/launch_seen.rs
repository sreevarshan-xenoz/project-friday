//! What a launch really did, from the compositor's own events (FRIDAY Live I7, Linux;
//! `docs/roadmap/friday-live.md` section 9).
//!
//! An exact open (`desktop_tool.rs`) answers at once, "Requested the launch of X.", and ends
//! `dispatched`. When Hyprland is the session, this module can say more, later, from what was
//! seen and nothing else: a new window of that app opened after the launch was sent, so the
//! request becomes `verified` and says "X opened." (past tense: true even if the window closes a
//! moment later). Nothing seen within [`BOUND`] (an app that was already open and only raised its
//! window, a slow app, a window of another class) leaves the answer `dispatched`. `started` is not
//! produced: the compositor reports no process start, and a splash cannot be told from a window
//! by anything it reports (a title word would call "Unsplash" a splash).
//!
//! The rules it keeps:
//! - subscribed before the send, at the real dispatch: [`Watch::begin`] connects to Hyprland's
//!   event socket (`socket2`) and drops whatever was already waiting on it (the baseline) right
//!   before the launch is sent, after any wait for an earlier action: a window opened before
//!   that is nobody's evidence;
//! - one watch per request, owned by [`Watches`] under the request's id and generation; it is
//!   started only after the request has ended and is checked against the request table when
//!   the update is made, so a cancelled, replaced or older request is never updated;
//! - no polling: the task sleeps in the socket's `read`, with one timer for the bound. A cancel
//!   for that request, or a newer launch, ends it at once. Private mode and panic are looked at
//!   whenever an event arrives and before anything is said, so nothing is written once the marker
//!   exists, and the socket closes at the latest when the bound runs out (there is no push for
//!   the marker file to end it sooner). Nothing is open at rest;
//! - a window's class is matched exactly, ignoring case, against the entry's `StartupWMClass`, or
//!   else its desktop id; never a program name (a wrapper, a runner, a terminal), never a prefix;
//! - titles and addresses are never read, kept, logged or written to state;
//! - no Hyprland (no socket): [`Watch::begin`] is `None` and everything is as before.

use std::collections::HashMap;
#[cfg(unix)]
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use friday_actions::{ActionAdapter, ActionRequest};
use serde_json::json;
#[cfg(unix)]
use tokio::io::{AsyncBufReadExt, BufReader};
#[cfg(unix)]
use tokio::net::UnixStream;
use tokio::sync::Notify;

/// How long after the launch was sent a window is waited for. My choice (section 9 says "a few
/// seconds, configurable" and section 20 gives no number): long enough for a cold start of a
/// browser on a laptop disk, short enough that an app which only raised its window is not
/// watched for long.
pub const BOUND: Duration = Duration::from_secs(8);

/// [`BOUND`], or `FRIDAY_LAUNCH_SEEN_SECS` (0.1 to 10: a diagnosis or a test, never needed; a
/// stray value cannot keep a socket open for long).
pub fn bound() -> Duration {
    std::env::var("FRIDAY_LAUNCH_SEEN_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| (0.1..=10.0).contains(s))
        .map_or(BOUND, Duration::from_secs_f64)
}

/// Whether nothing may be said about windows any more: private mode, or the panic switch in
/// `state_dir`. Read whenever an event arrives and before the update (both are files; nothing
/// tells the daemon when they change).
pub fn hushed(private: impl Fn() -> bool, state_dir: &std::path::Path) -> bool {
    private() || crate::hard_switches::panic_on(state_dir)
}

/// The sentence the person is told once a window was seen.
pub fn said(name: &str) -> String {
    format!("{name} opened.")
}

/// How long subscribing to the event socket may take in all (and one connection in it) before
/// it counts as no socket.
#[cfg(unix)]
const CONNECT: Duration = Duration::from_millis(200);
/// How much of what the socket already holds is dropped as the baseline; more than this is a
/// flood, and the launch goes without a watch rather than waiting on it.
#[cfg(unix)]
const BASELINE_CAP: usize = 64 * 1024;

/// A subscription to the window events of one launch: Hyprland's event socket (Linux), or the
/// Windows host's window watch (I13).
#[derive(Debug)]
pub struct Watch {
    kind: Kind,
    /// When the watch began, right before the launch was sent: the bound counts from here.
    sent: Instant,
}

#[derive(Debug)]
enum Kind {
    #[cfg(unix)]
    Hypr {
        stream: UnixStream,
        /// The window classes the app's windows have, lower case.
        classes: Vec<String>,
    },
    Host(HostWatch),
}

/// Slack on top of the bound before a host that never answers is given up on (a hung host must
/// not keep a watch open); the host ends its own watch at the bound.
const HOST_GRACE: Duration = Duration::from_secs(2);

/// The Windows host's window watch for one launch. The host subscribed and took its baseline
/// when it started the program (the `openstart` that carried `id`); [`Watch::wait`] asks it, on
/// its own connection, whether a new window of that program was seen (`watch_window`). Dropped
/// before it was waited on (a cancel, a replacing launch), it tells the host to close the watch.
struct HostWatch {
    id: String,
    host: Arc<dyn ActionAdapter>,
    waited: bool,
}

impl std::fmt::Debug for HostWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostWatch").finish_non_exhaustive()
    }
}

impl Drop for HostWatch {
    fn drop(&mut self) {
        if self.waited {
            return;
        }
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let (host, id) = (self.host.clone(), std::mem::take(&mut self.id));
            runtime.spawn(async move {
                let _ = host
                    .execute(ActionRequest::new(
                        "desktop",
                        "watch_window",
                        json!({ "id": id, "cancel": true }),
                    ))
                    .await;
            });
        }
    }
}

/// Hyprland's event sockets: the instance the environment names, else every instance folder,
/// newest first (a service starts without the variable, and the newest folder can be a stale
/// one a crashed session left). Reads the folder: call it off the async threads.
#[cfg(unix)]
fn socket_paths() -> Vec<PathBuf> {
    let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()) else {
        return Vec::new();
    };
    let hypr = PathBuf::from(runtime).join("hypr");
    if let Some(sig) = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").filter(|s| !s.is_empty()) {
        return vec![hypr.join(sig).join(".socket2.sock")];
    }
    let mut dirs: Vec<_> = std::fs::read_dir(&hypr)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| (e.metadata().and_then(|m| m.modified()).ok(), e.path()))
        .collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.0));
    dirs.into_iter()
        .take(4)
        .map(|(_, d)| d.join(".socket2.sock"))
        .collect()
}

impl Watch {
    /// The watch of a launch the Windows host was asked to watch under `id` (I13), made right
    /// before the `openstart` that carries `id` is sent: the bound counts from here.
    pub fn host(id: String, host: Arc<dyn ActionAdapter>) -> Watch {
        Watch {
            kind: Kind::Host(HostWatch {
                id,
                host,
                waited: false,
            }),
            sent: Instant::now(),
        }
    }
}

#[cfg(unix)]
impl Watch {
    /// Subscribes, and takes the baseline: every event already waiting is dropped. Call it
    /// right before the launch is sent. `None` when there is no Hyprland socket, the app has no
    /// class to look for, or no connection is made quickly: the answer is then what it was.
    pub async fn begin(classes: Vec<String>) -> Option<Watch> {
        if classes.is_empty() {
            return None;
        }
        // One budget for the whole subscription (the folder read and every connect), so a slow
        // or stale socket can never hold the launch back for more than [`CONNECT`].
        tokio::time::timeout(CONNECT, async {
            let paths = tokio::task::spawn_blocking(socket_paths).await.ok()?;
            for path in paths {
                if let Some(w) = Self::begin_at(path, classes.clone()).await {
                    return Some(w);
                }
            }
            None
        })
        .await
        .ok()
        .flatten()
    }

    pub(crate) async fn begin_at(path: PathBuf, classes: Vec<String>) -> Option<Watch> {
        if classes.is_empty() {
            return None;
        }
        let stream = tokio::time::timeout(CONNECT, UnixStream::connect(path))
            .await
            .ok()?
            .ok()?;
        Self::from_stream(stream, classes)
    }

    fn from_stream(stream: UnixStream, classes: Vec<String>) -> Option<Watch> {
        // Baseline: what the socket already holds happened before the launch.
        let mut buf = [0u8; 4096];
        let mut dropped = 0;
        loop {
            match stream.try_read(&mut buf) {
                Ok(0) => return None,
                Ok(n) => {
                    dropped += n;
                    if dropped > BASELINE_CAP {
                        return None;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => return None,
            }
        }
        Some(Watch {
            kind: Kind::Hypr {
                stream,
                classes: classes.iter().map(|c| c.to_lowercase()).collect(),
            },
            sent: Instant::now(),
        })
    }

    /// Whether one event line is a new window of the app. Only the class is looked at; the
    /// address and the title are not read.
    fn is_the_app(classes: &[String], line: &str) -> bool {
        let Some(data) = line.strip_prefix("openwindow>>") else {
            return false;
        };
        // `address,workspace,class,title`
        data.split(',')
            .nth(2)
            .is_some_and(|class| classes.contains(&class.to_lowercase()))
    }
}

impl Watch {
    /// Waits for the window: `Some` is how long after the launch was sent it opened. `None` is
    /// nothing within the bound, an end signal, or private mode. It sleeps on the socket (or on
    /// the host's answer); the only timer is the bound.
    pub async fn wait(
        self,
        bound: Duration,
        end: &Notify,
        private: impl Fn() -> bool,
    ) -> Option<Duration> {
        let Watch { kind, sent } = self;
        let deadline = tokio::time::Instant::from_std(sent) + bound;
        match kind {
            #[cfg(unix)]
            Kind::Hypr { stream, classes } => {
                let mut lines = BufReader::new(stream).lines();
                loop {
                    let line = tokio::select! {
                        _ = end.notified() => return None,
                        l = tokio::time::timeout_at(deadline, lines.next_line()) => match l {
                            Ok(Ok(Some(l))) => l,
                            // Timed out, or the socket closed or failed: nothing was seen.
                            _ => return None,
                        },
                    };
                    if private() {
                        return None;
                    }
                    if Self::is_the_app(&classes, &line) {
                        let at = sent.elapsed();
                        return (!private()).then_some(at);
                    }
                }
            }
            Kind::Host(mut watch) => {
                watch.waited = true;
                let call = watch.host.execute(ActionRequest::new(
                    "desktop",
                    "watch_window",
                    json!({ "id": watch.id }),
                ));
                // Dropping the call on a cancel or at the end closes its connection, and the
                // host then ends its watch (a cancel also sends the explicit end: see below).
                let res = tokio::select! {
                    _ = end.notified() => {
                        // Also told to close, in case the call had not connected yet.
                        watch.waited = false;
                        return None;
                    }
                    r = tokio::time::timeout_at(deadline + HOST_GRACE, call) => r.ok()?,
                };
                if !res.success {
                    return None;
                }
                let seen = res.output.get("seen")?.as_bool()?;
                if private() {
                    if seen {
                        tracing::info!(
                            "launch watch: a window was seen, but private mode began: nothing said"
                        );
                    }
                    return None;
                }
                let at = Duration::from_millis(res.output.get("ms")?.as_u64()?);
                (seen && !private()).then_some(at)
            }
        }
    }
}

/// The names an app's windows go by: its `StartupWMClass` when the entry says one (the app's
/// own word for its windows), else its desktop id; lower case. Never a program name: a wrapper,
/// a runner or a terminal in `Exec` says nothing about the window (`env`, `sh`, `flatpak`,
/// `python`, `electron`, `foot -e htop`). An app that shares its browser's class and has no
/// `StartupWMClass` therefore stays `dispatched`.
pub fn classes_of(id: &str, wm_class: &str) -> Vec<String> {
    let name = if wm_class.trim().is_empty() {
        id.trim_end_matches(".desktop")
    } else {
        wm_class
    };
    let name = name.trim().to_lowercase();
    if name.is_empty() {
        Vec::new()
    } else {
        vec![name]
    }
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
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
    /// barrier (a channel), never on a timer. Dropping `release` closes the server's side.
    struct Fake {
        dir: PathBuf,
        release: tokio::sync::mpsc::UnboundedSender<String>,
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.dir).ok();
        }
    }

    /// Connects a client, writes `baseline` at once (what happened before the subscription),
    /// and waits until it sits in the client's buffer. Returns the watch begun after it.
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
        if !baseline.is_empty() {
            stream.readable().await.unwrap();
        }
        let watch = Watch::from_stream(stream, names(classes));
        (Fake { dir, release }, watch)
    }

    fn never() -> bool {
        false
    }

    const LONG: Duration = Duration::from_secs(3600);

    #[tokio::test]
    async fn a_new_window_of_the_app_is_seen_and_the_baseline_is_not_evidence() {
        // A window of the app opened before the subscription: the baseline, dropped.
        let (fake, watch) = subscribe(&["openwindow>>0x1,1,firefox,Old"], &["firefox"]).await;
        let end = Notify::new();
        fake.release
            .send("openwindow>>0x2,1,Firefox,New".into())
            .unwrap();
        assert!(watch.unwrap().wait(LONG, &end, never).await.is_some());
    }

    #[tokio::test]
    async fn only_the_baseline_is_nothing() {
        let (fake, watch) = subscribe(&["openwindow>>0x1,1,firefox,Old"], &["firefox"]).await;
        let w = watch.unwrap();
        let end = Notify::new();
        let waiting = tokio::spawn(async move { w.wait(LONG, &end, never).await });
        // The server ends with nothing after the baseline.
        drop(fake);
        assert_eq!(waiting.await.unwrap(), None);
    }

    #[tokio::test]
    async fn another_app_a_similar_class_and_other_events_are_not_this_app() {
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
        let waiting = tokio::spawn(async move { w.wait(LONG, &end, never).await });
        drop(fake);
        assert_eq!(waiting.await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_title_never_decides_and_a_window_that_closes_still_opened() {
        let (fake, watch) = subscribe(&[], &["firefox"]).await;
        let end = Notify::new();
        // "Unsplash" and a splash-looking title are windows like any other: no title is read.
        fake.release
            .send("openwindow>>0x2,1,firefox,Unsplash".into())
            .unwrap();
        fake.release.send("closewindow>>0x2".into()).unwrap();
        assert!(watch.unwrap().wait(LONG, &end, never).await.is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_within_the_bound_is_nothing_and_the_socket_closes() {
        let (fake, watch) = subscribe(&[], &["firefox"]).await;
        let end = Notify::new();
        let r = watch.unwrap().wait(BOUND, &end, never).await;
        assert_eq!(r, None);
        // The watch is gone with its socket: the server's next write has nobody to reach.
        let mut closed = false;
        for _ in 0..100 {
            if fake
                .release
                .send("openwindow>>0x2,1,firefox,Late".into())
                .is_err()
            {
                closed = true;
                break;
            }
            tokio::task::yield_now().await;
        }
        assert!(closed, "the socket was closed with the watch");
    }

    /// The window arrives just as the bound runs out: the one that is read in time counts and
    /// the one after the deadline does not.
    #[tokio::test(start_paused = true)]
    async fn a_window_while_the_wait_runs_out_counts_and_one_after_it_does_not() {
        let (fake, watch) = subscribe(&[], &["firefox"]).await;
        let end = Notify::new();
        let w = watch.unwrap();
        let waiting =
            tokio::spawn(async move { w.wait(Duration::from_secs(8), &end, never).await });
        tokio::time::sleep(Duration::from_millis(7900)).await;
        fake.release
            .send("openwindow>>0x2,1,firefox,Slow".into())
            .unwrap();
        assert!(waiting.await.unwrap().is_some());

        let (fake, watch) = subscribe(&[], &["firefox"]).await;
        let w = watch.unwrap();
        let end = Notify::new();
        let waiting =
            tokio::spawn(async move { w.wait(Duration::from_secs(8), &end, never).await });
        tokio::time::sleep(Duration::from_millis(8100)).await;
        let _ = fake
            .release
            .send("openwindow>>0x3,1,firefox,TooLate".into());
        assert_eq!(waiting.await.unwrap(), None);
    }

    #[tokio::test]
    async fn the_end_signal_ends_the_wait_at_once() {
        let (_fake, watch) = subscribe(&[], &["firefox"]).await;
        let end = Arc::new(Notify::new());
        let e = end.clone();
        let w = watch.unwrap();
        let waiting = tokio::spawn(async move { w.wait(LONG, &e, never).await });
        end.notify_one();
        assert_eq!(waiting.await.unwrap(), None);
    }

    /// Private mode flips DURING the wait: the window that comes after says nothing.
    #[tokio::test]
    async fn private_mode_beginning_during_the_wait_says_nothing() {
        let (fake, watch) = subscribe(&[], &["firefox"]).await;
        let end = Notify::new();
        let private = Arc::new(AtomicBool::new(false));
        let p = private.clone();
        let w = watch.unwrap();
        let waiting =
            tokio::spawn(async move { w.wait(LONG, &end, move || p.load(Ordering::SeqCst)).await });
        // An event of no interest arrives (the wait is running), then private mode begins,
        // then the window.
        fake.release.send("activewindowv2>>0x1".into()).unwrap();
        private.store(true, Ordering::SeqCst);
        fake.release
            .send("openwindow>>0x2,1,firefox,New".into())
            .unwrap();
        assert_eq!(waiting.await.unwrap(), None);
    }

    #[tokio::test]
    async fn no_socket_no_class_or_a_flood_is_no_watch() {
        let d = dir("none");
        assert!(Watch::begin_at(d.join("missing.sock"), names(&["firefox"]))
            .await
            .is_none());
        let path = d.join("s.sock");
        let listener = UnixListener::bind(&path).unwrap();
        assert!(Watch::begin_at(path.clone(), Vec::new()).await.is_none());
        // A socket that never stops talking: the baseline is capped and the launch goes without.
        let (loaded_tx, loaded_rx) = tokio::sync::oneshot::channel();
        let flood = tokio::spawn(async move {
            let (mut conn, _) = listener.accept().await.unwrap();
            let chunk = vec![b'x'; 128 * 1024];
            conn.write_all(&chunk).await.unwrap();
            let _ = loaded_tx.send(());
            while conn.write_all(&chunk).await.is_ok() {}
        });
        let stream = UnixStream::connect(&path).await.unwrap();
        loaded_rx.await.unwrap();
        assert!(
            Watch::from_stream(stream, names(&["firefox"])).is_none(),
            "a flood is not waited on"
        );
        flood.abort();
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn classes_are_the_wm_class_else_the_id_and_never_a_program() {
        assert_eq!(
            classes_of("org.mozilla.firefox", ""),
            ["org.mozilla.firefox"]
        );
        assert_eq!(
            classes_of("files", "org.example.Files"),
            ["org.example.files"]
        );
        assert_eq!(classes_of("foot.desktop", " "), ["foot"]);
        assert!(classes_of("", "").is_empty());
    }

    /// Panic beginning DURING the wait (the marker file appears): the window after it says
    /// nothing, as with private mode.
    #[tokio::test]
    async fn panic_beginning_during_the_wait_says_nothing() {
        let state = dir("panic");
        let (fake, watch) = subscribe(&[], &["firefox"]).await;
        let end = Notify::new();
        let d = state.clone();
        let w = watch.unwrap();
        let waiting =
            tokio::spawn(async move { w.wait(LONG, &end, move || hushed(never, &d)).await });
        fake.release.send("activewindowv2>>0x1".into()).unwrap();
        std::fs::write(state.join("panic"), "").unwrap();
        fake.release
            .send("openwindow>>0x2,1,firefox,New".into())
            .unwrap();
        assert_eq!(waiting.await.unwrap(), None);
        assert!(hushed(never, &state));
        std::fs::remove_dir_all(state).ok();
    }

    #[test]
    fn the_bound_is_clamped() {
        std::env::set_var("FRIDAY_LAUNCH_SEEN_SECS", "3600");
        assert_eq!(bound(), BOUND);
        std::env::set_var("FRIDAY_LAUNCH_SEEN_SECS", "nan");
        assert_eq!(bound(), BOUND);
        std::env::set_var("FRIDAY_LAUNCH_SEEN_SECS", "2.5");
        assert_eq!(bound(), Duration::from_millis(2500));
        std::env::remove_var("FRIDAY_LAUNCH_SEEN_SECS");
    }

    async fn pending(w: &Watches, id: &str, generation: u64) -> Fake {
        let (fake, watch) = subscribe(&[], &["foot"]).await;
        w.register(id, generation, "Foot", watch.unwrap());
        fake
    }

    /// An ended watch's id is gone, and the end signal is what the running task waits on.
    #[tokio::test]
    async fn a_watch_is_taken_once_ended_by_its_id_and_replaced_by_a_newer_launch() {
        let w = Watches::default();
        let _a = pending(&w, "r1", 1).await;
        let (generation, name, watch, end) = w.take("r1").expect("registered");
        assert_eq!((generation, name.as_str()), (1, "Foot"));
        assert!(w.take("r1").is_none(), "taken once");
        let waiting = tokio::spawn(async move { watch.wait(LONG, &end, never).await });
        // Another id ends nothing of it; its own id does, and the task wakes.
        w.end("r2");
        assert!(!waiting.is_finished());
        w.end("r1");
        assert_eq!(waiting.await.unwrap(), None);
        assert!(!w.done("r1"), "ended from outside: nothing left to report");
        // A newer launch replaces an older watch that was never started.
        let _b = pending(&w, "r3", 3).await;
        let _c = pending(&w, "r4", 4).await;
        assert!(w.take("r3").is_none());
        assert!(w.take("r4").is_some());
        // Private mode ends them all.
        let _d = pending(&w, "r5", 5).await;
        w.end_all();
        assert!(w.is_empty());
    }
}

/// The Windows host's watch (I13), against a stand-in host: the decision of which window counts is
/// the host's (`windows-host.Tests`); here only what the daemon does with the host's answer.
#[cfg(test)]
mod host_tests {
    use super::*;
    use async_trait::async_trait;
    use serde_json::Value;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::sync::oneshot;

    /// A host whose `watch_window` waits until the test releases it, and which records what
    /// it was asked and whether a waiting call was dropped (the connection closing).
    struct FakeHost {
        calls: Mutex<Vec<Value>>,
        release: Mutex<Option<oneshot::Receiver<friday_actions::ActionResult>>>,
        dropped: Arc<AtomicBool>,
        asked: Arc<Notify>,
    }

    struct OnDrop(Arc<AtomicBool>);
    impl Drop for OnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    impl FakeHost {
        fn new() -> (Arc<FakeHost>, oneshot::Sender<friday_actions::ActionResult>) {
            let (tx, rx) = oneshot::channel();
            let host = Arc::new(FakeHost {
                calls: Mutex::default(),
                release: Mutex::new(Some(rx)),
                dropped: Arc::default(),
                asked: Arc::default(),
            });
            (host, tx)
        }
        fn asked(&self) -> Vec<Value> {
            self.calls.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl ActionAdapter for FakeHost {
        fn tool(&self) -> &str {
            "desktop"
        }
        fn actions(&self) -> Vec<&str> {
            vec![]
        }
        async fn execute(&self, req: ActionRequest) -> friday_actions::ActionResult {
            assert_eq!(req.action, "watch_window");
            self.calls.lock().unwrap().push(req.parameters.clone());
            if req.parameters.get("cancel").is_some_and(|c| c == true) {
                self.asked.notify_one();
                return friday_actions::ActionResult::success(json!({"seen": false}));
            }
            let rx = self.release.lock().unwrap().take();
            let _guard = OnDrop(self.dropped.clone());
            self.asked.notify_one();
            match rx {
                Some(rx) => rx
                    .await
                    .unwrap_or_else(|_| friday_actions::ActionResult::error("HostUnavailable")),
                None => friday_actions::ActionResult::error("no second wait"),
            }
        }
    }

    fn seen_at(ms: u64) -> friday_actions::ActionResult {
        friday_actions::ActionResult::success(json!({"seen": true, "ms": ms, "watching": true}))
    }

    const LONG: Duration = Duration::from_secs(3600);

    fn never() -> bool {
        false
    }

    #[tokio::test]
    async fn a_window_the_host_saw_is_the_answer_with_the_hosts_own_time() {
        let (host, release) = FakeHost::new();
        let watch = Watch::host("req-1".into(), host.clone());
        let end = Notify::new();
        release.send(seen_at(120)).ok();
        let at = watch.wait(LONG, &end, never).await;
        assert_eq!(at, Some(Duration::from_millis(120)));
        assert_eq!(host.asked(), vec![json!({"id": "req-1"})]);
    }

    #[tokio::test]
    async fn no_window_seen_is_nothing() {
        let (host, release) = FakeHost::new();
        let end = Notify::new();
        release
            .send(friday_actions::ActionResult::success(
                json!({"seen": false, "ms": 0, "watching": true}),
            ))
            .ok();
        assert_eq!(
            Watch::host("r".into(), host).wait(LONG, &end, never).await,
            None
        );
    }

    #[tokio::test]
    async fn an_old_host_a_dead_host_and_a_garbled_answer_are_nothing() {
        for answer in [
            friday_actions::ActionResult::error("Unknown:no handler for windows.watchwindow"),
            friday_actions::ActionResult::error("HostUnavailable"),
            friday_actions::ActionResult::success(json!({"ok": true})),
            friday_actions::ActionResult::success(json!({"seen": "yes", "ms": 5})),
            friday_actions::ActionResult::success(json!(null)),
        ] {
            let (host, release) = FakeHost::new();
            release.send(answer).ok();
            let end = Notify::new();
            assert_eq!(
                Watch::host("r".into(), host).wait(LONG, &end, never).await,
                None
            );
        }
    }

    #[tokio::test]
    async fn the_host_going_away_during_the_wait_is_nothing() {
        let (host, release) = FakeHost::new();
        let end = Notify::new();
        let waiting = tokio::spawn({
            let w = Watch::host("r".into(), host.clone());
            async move { w.wait(LONG, &end, never).await }
        });
        host.asked.notified().await;
        // The stand-in's side closes without an answer (the host was killed).
        drop(release);
        assert_eq!(waiting.await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_cancel_ends_the_wait_at_once_closes_the_call_and_tells_the_host() {
        let (host, _release) = FakeHost::new();
        let end = Arc::new(Notify::new());
        let waiting = tokio::spawn({
            let (w, end) = (Watch::host("r".into(), host.clone()), end.clone());
            async move { w.wait(LONG, &end, never).await }
        });
        host.asked.notified().await;
        assert!(!host.dropped.load(Ordering::SeqCst));
        end.notify_one();
        assert_eq!(waiting.await.unwrap(), None);
        assert!(
            host.dropped.load(Ordering::SeqCst),
            "the call to the host was dropped, which closes its connection"
        );
        // And the explicit end follows, for a call that had not connected yet.
        host.asked.notified().await;
        assert_eq!(
            host.asked(),
            vec![json!({"id": "r"}), json!({"id": "r", "cancel": true})]
        );
    }

    #[tokio::test]
    async fn private_mode_beginning_during_the_wait_says_nothing() {
        let (host, release) = FakeHost::new();
        let flag = Arc::new(AtomicBool::new(false));
        let end = Notify::new();
        let f = flag.clone();
        let waiting = tokio::spawn({
            let w = Watch::host("r".into(), host.clone());
            async move { w.wait(LONG, &end, move || f.load(Ordering::SeqCst)).await }
        });
        // The wait is under way (the host was asked); private mode begins; only then the window.
        host.asked.notified().await;
        flag.store(true, Ordering::SeqCst);
        release.send(seen_at(10)).ok();
        assert_eq!(waiting.await.unwrap(), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_host_that_never_answers_is_given_up_after_the_bound_and_a_little_more() {
        let (host, _release) = FakeHost::new();
        let end = Notify::new();
        let t0 = tokio::time::Instant::now();
        let at = Watch::host("r".into(), host.clone())
            .wait(Duration::from_secs(8), &end, never)
            .await;
        assert_eq!(at, None);
        let waited = t0.elapsed();
        assert!(
            waited >= Duration::from_secs(8)
                && waited <= Duration::from_secs(8) + HOST_GRACE + Duration::from_millis(50),
            "{waited:?}"
        );
        assert!(host.dropped.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn a_watch_dropped_before_it_was_waited_on_tells_the_host_to_close_it() {
        let (host, _release) = FakeHost::new();
        drop(Watch::host("req-9".into(), host.clone()));
        host.asked.notified().await;
        assert_eq!(host.asked(), vec![json!({"id": "req-9", "cancel": true})]);
    }

    #[tokio::test]
    async fn the_registry_replaces_ends_and_never_starts_a_cancelled_host_watch() {
        let (host, _release) = FakeHost::new();
        let watches = Watches::default();
        watches.register("a", 1, "Notepad", Watch::host("a".into(), host.clone()));
        // A newer launch replaces it: the older one is told to close.
        let (host2, _r2) = FakeHost::new();
        watches.register("b", 2, "Paint", Watch::host("b".into(), host2.clone()));
        host.asked.notified().await;
        assert_eq!(host.asked(), vec![json!({"id": "a", "cancel": true})]);
        // A cancel for it ends it; a stale id touches nothing.
        watches.end("no-such");
        assert!(!watches.is_empty());
        watches.end("b");
        host2.asked.notified().await;
        assert!(watches.is_empty());
        assert_eq!(host2.asked(), vec![json!({"id": "b", "cancel": true})]);
    }
}
