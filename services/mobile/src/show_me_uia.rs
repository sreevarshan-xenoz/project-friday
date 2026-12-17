//! The Windows control source for "show me where" and "point at one control
//! and ask": the windows host's UI Automation reads (`windows.ui_controls`,
//! `windows.ui_locate`, `windows.ui_at_point`) behind [`ControlSource`], the
//! way the accessibility bus is on Linux. The host reads the window in front
//! only, drops password fields before it names them, and returns places in
//! screen pixels; this turns its replies into [`Control`]s, [`Bounds`] and
//! [`PointAt`], and masks and trims them the way the Linux side does.
//!
//! Built on every platform, so it is tested against a stand-in host; the
//! daemon uses it on Windows (see [`UiaControls::for_current_session`]).

use std::sync::Arc;

use async_trait::async_trait;
use friday_actions::{ActionAdapter, ActionRequest};
use serde_json::{json, Value};

use crate::show_me::{
    pointed_text_in_mode, secret_control, Bounds, Control, ControlSource, PointAt, Pointed,
    Snapshot,
};

/// The host's UI Automation reads, over its pipe (or a stand-in in tests).
pub struct UiaControls {
    host: Arc<dyn ActionAdapter>,
}

impl UiaControls {
    pub fn new(host: Arc<dyn ActionAdapter>) -> Self {
        Self { host }
    }

    /// Over the running host's pipe for this session (`FRIDAY_SESSION`, else
    /// "default", the name the host listens on).
    #[cfg(windows)]
    pub fn for_current_session() -> Self {
        let session = std::env::var("FRIDAY_SESSION").unwrap_or_else(|_| "default".into());
        Self::new(Arc::new(friday_windows::WindowsAdapter::for_session(
            &session,
        )))
    }

    /// One read: the host's answer, or its error code (`WindowNotFound`,
    /// `UIAUnavailable`, `HostUnavailable`...).
    async fn call(&self, verb: &str, params: Value) -> Result<Value, String> {
        let res = self
            .host
            .execute(ActionRequest::new("windows", verb, params))
            .await;
        if res.success {
            Ok(res.output)
        } else {
            Err(res.error.unwrap_or_else(|| "failed".into()))
        }
    }
}

/// `windows.ui_controls` reply to controls: the host's id is the control's
/// `path` (what `locate` gives back), the window's app its `app`. A reply with
/// no controls is `None` (that window has no tree to read, or it is elevated).
pub fn controls_from(reply: &Value) -> Option<Vec<Control>> {
    let app = reply["app"].as_str().unwrap_or("").to_string();
    // The host names a control's parent by its name only: a parent called
    // what the window is called is the window.
    let title = reply["title"].as_str().unwrap_or("").trim().to_string();
    let text = |c: &Value, k: &str| c[k].as_str().unwrap_or("").to_string();
    let controls: Vec<Control> = reply["controls"]
        .as_array()?
        .iter()
        .filter(|c| c["id"].as_str().is_some_and(|id| !id.is_empty()))
        .map(|c| Control {
            path: text(c, "id"),
            role: text(c, "role"),
            name: text(c, "name"),
            parent: text(c, "parent"),
            parent_window: !title.is_empty() && text(c, "parent").trim() == title,
            app: app.clone(),
        })
        .collect();
    (!controls.is_empty()).then_some(controls)
}

/// `windows.ui_locate` reply to a place on the screen.
pub fn bounds_from(reply: &Value) -> Result<Bounds, String> {
    let n = |k: &str| reply[k].as_i64();
    let (Some(x), Some(y), Some(w), Some(h)) = (n("x"), n("y"), n("width"), n("height")) else {
        return Err("the host gave no place".into());
    };
    if w <= 0 || h <= 0 {
        return Err("the control has no size".into());
    }
    Ok(Bounds {
        x: x as i32,
        y: y as i32,
        width: w as u32,
        height: h as u32,
    })
}

/// `windows.ui_at_point` reply to what a point ask is told. A password field
/// (the host says `secret`, or the control reads as one: a card number, a key)
/// is `Secret`; a reply without a control is `Nothing`. Only roles and names go
/// on: never a value, and a neighbour that reads as a secret is left out.
/// In private mode (`private`) the name of a window-role element is left out.
pub fn point_from(reply: &Value, private: bool) -> PointAt {
    if reply["secret"].as_bool() == Some(true) {
        return PointAt::Secret;
    }
    let pair = |n: &Value| {
        (
            n["role"].as_str().unwrap_or("").to_string(),
            n["name"].as_str().unwrap_or("").to_string(),
        )
    };
    let (role, name) = pair(&reply["element"]);
    if role.is_empty() {
        return PointAt::Nothing;
    }
    let reads_secret = |role: &str, name: &str| {
        secret_control(&Control {
            role: role.into(),
            name: name.into(),
            ..Default::default()
        })
    };
    if reads_secret(&role, &name) {
        return PointAt::Secret;
    }
    let parent = reply["parent"]
        .is_object()
        .then(|| pair(&reply["parent"]))
        .filter(|(r, n)| !reads_secret(r, n));
    let near: Vec<(String, String)> = reply["siblings"]
        .as_array()
        .map(|s| {
            s.iter()
                .map(pair)
                .filter(|(r, n)| !reads_secret(r, n))
                .collect()
        })
        .unwrap_or_default();
    let b: Vec<i64> = reply["bounds"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default();
    let bounds = match b.as_slice() {
        [x, y, w, h] if *w > 0 && *h > 0 => Some(Bounds {
            x: *x as i32,
            y: *y as i32,
            width: *w as u32,
            height: *h as u32,
        }),
        _ => None,
    };
    PointAt::Found(Pointed {
        text: pointed_text_in_mode(
            &role,
            &name,
            parent.as_ref().map(|(r, n)| (r.as_str(), n.as_str())),
            &near,
            private,
        ),
        bounds,
    })
}

#[async_trait]
impl ControlSource for UiaControls {
    async fn controls(&self) -> Option<Vec<Control>> {
        controls_from(&self.call("ui_controls", json!({})).await.ok()?)
    }

    async fn snapshot(&self) -> Option<Snapshot> {
        let reply = self.call("ui_controls", json!({})).await.ok()?;
        // The host reads the window in front only, so the list is that window's
        // (a dialog in front is what is listed) and there is no cap-hidden window
        // to count: `windows` stays unknown. The app's name is what it calls it.
        let app = reply["app"].as_str().unwrap_or("").to_string();
        Some(Snapshot {
            app_name: app.clone(),
            app,
            title: reply["title"].as_str().unwrap_or("").to_string(),
            controls: controls_from(&reply)?,
            pid: 0,
            windows: None,
        })
    }

    async fn locate(&self, control: &Control) -> Result<Bounds, String> {
        bounds_from(
            &self
                .call("ui_locate", json!({ "id": control.path }))
                .await?,
        )
    }

    async fn control_at(&self, x: i64, y: i64) -> PointAt {
        match self
            .call("ui_at_point", json!({ "x": x, "y": y, "focused": false }))
            .await
        {
            Ok(reply) => point_from(&reply, crate::find_launch::private_here()),
            Err(_) => PointAt::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use friday_actions::ActionResult;
    use std::sync::Mutex;

    /// A stand-in for the host: fixed replies by verb, and a record of what was asked.
    struct Host {
        calls: Mutex<Vec<(String, Value)>>,
        replies: Vec<(&'static str, Result<Value, &'static str>)>,
    }

    impl Host {
        fn new(replies: Vec<(&'static str, Result<Value, &'static str>)>) -> Arc<Self> {
            Arc::new(Self {
                calls: Mutex::new(vec![]),
                replies,
            })
        }
    }

    #[async_trait]
    impl ActionAdapter for Host {
        fn tool(&self) -> &str {
            "windows"
        }
        fn actions(&self) -> Vec<&str> {
            vec![]
        }
        async fn execute(&self, req: ActionRequest) -> ActionResult {
            self.calls
                .lock()
                .unwrap()
                .push((req.action.clone(), req.parameters.clone()));
            match self.replies.iter().find(|(v, _)| *v == req.action) {
                Some((_, Ok(v))) => ActionResult::success(v.clone()),
                Some((_, Err(e))) => ActionResult::error(*e),
                None => ActionResult::error("HostUnavailable"),
            }
        }
    }

    fn listing() -> Value {
        json!({
            "app": "notepad", "title": "notes.txt - Notepad",
            "window": {"x": 100, "y": 50, "width": 800, "height": 600},
            "controls": [
                {"id": "c1", "role": "MenuItem", "name": "File", "parent": "Application", "bounds": [110, 80, 40, 24]},
                {"id": "c2", "role": "Button", "name": "Save", "parent": "Toolbar", "bounds": [160, 80, 30, 24]},
                {"id": "", "role": "Button", "name": "no id", "parent": "", "bounds": [0, 0, 1, 1]}
            ],
            "truncated": false
        })
    }

    #[test]
    fn controls_carry_the_hosts_id_and_the_app() {
        let got = controls_from(&listing()).unwrap();
        assert_eq!(got.len(), 2, "a control without an id is left out");
        assert_eq!(got[1].path, "c2");
        assert_eq!(got[1].role, "Button");
        assert_eq!(got[1].name, "Save");
        assert_eq!(got[1].parent, "Toolbar");
        assert_eq!(got[1].app, "notepad");
        // None to list is "no tree", not an empty list.
        assert!(controls_from(&json!({"app": "x", "controls": []})).is_none());
        assert!(controls_from(&json!(null)).is_none());
        // A truncated listing is still a listing.
        let mut cut = listing();
        cut["truncated"] = json!(true);
        assert_eq!(controls_from(&cut).unwrap().len(), 2);
    }

    #[test]
    fn a_place_is_screen_pixels_with_a_size() {
        assert_eq!(
            bounds_from(&json!({"x": -1920, "y": 40, "width": 90, "height": 30})),
            Ok(Bounds {
                x: -1920,
                y: 40,
                width: 90,
                height: 30
            }),
            "a monitor to the left has negative places"
        );
        assert!(bounds_from(&json!({"x": 1, "y": 2, "width": 0, "height": 30})).is_err());
        assert!(bounds_from(&json!({"x": 1})).is_err());
    }

    fn at_point() -> Value {
        json!({
            "app": "notepad", "title": "notes.txt - Notepad",
            "bounds": [160, 80, 30, 24],
            "element": {"role": "Button", "name": "Save", "value": "typed text that must not be sent"},
            "parent": {"role": "ToolBar", "name": "Toolbar"},
            "ancestors": [{"role": "ToolBar", "name": "Toolbar"}],
            "siblings": [
                {"role": "Button", "name": "Open"},
                {"role": "Edit", "name": "Card number"},
                {"role": "Button", "name": "Print"}
            ]
        })
    }

    #[test]
    fn a_pointed_control_is_roles_and_names_with_its_place() {
        let PointAt::Found(p) = point_from(&at_point(), false) else {
            panic!("a control")
        };
        assert_eq!(
            p.text,
            "Pointed at: Button: Save\nInside: ToolBar: Toolbar\nNext to it:\nButton: Open\nButton: Print"
        );
        assert!(!p.text.contains("typed text"), "never a value: {}", p.text);
        assert_eq!(
            p.bounds,
            Some(Bounds {
                x: 160,
                y: 80,
                width: 30,
                height: 24
            })
        );
    }

    #[test]
    fn a_password_or_card_field_is_secret_with_no_fallback() {
        // The host's own word for a password field: nothing else came with it.
        assert_eq!(point_from(&json!({"secret": true}), false), PointAt::Secret);
        // A field that reads as a secret by its name, though the host did not say.
        for (role, name) in [("Edit", "Credit card number"), ("Edit", "CVV")] {
            let reply = json!({"bounds": [0, 0, 9, 9], "element": {"role": role, "name": name}});
            assert_eq!(point_from(&reply, false), PointAt::Secret, "{name}");
        }
        // A name that holds a key is masked, not refused: a button may be asked about.
        let key = format!("sk-{}", "a1B2c3D4e5F6g7H8i9J0k1L2");
        let reply = json!({"bounds": [0, 0, 9, 9], "element": {"role": "Button", "name": format!("Copy {key}")}});
        let PointAt::Found(p) = point_from(&reply, false) else {
            panic!("a button may be asked about")
        };
        assert!(
            !p.text.contains(&key) && p.text.contains("[secret masked]"),
            "{}",
            p.text
        );
    }

    #[test]
    fn nothing_at_the_point_is_nothing() {
        assert_eq!(point_from(&json!({}), false), PointAt::Nothing);
        assert_eq!(point_from(&json!(null), false), PointAt::Nothing);
        // A control with no usable place is still found, without an anchor.
        let reply = json!({"bounds": [0, 0, 0, 0], "element": {"role": "Button", "name": "Go"}});
        let PointAt::Found(p) = point_from(&reply, false) else {
            panic!("found")
        };
        assert_eq!(p.bounds, None);
    }

    #[tokio::test]
    async fn the_source_asks_the_host_for_each_read() {
        let host = Host::new(vec![
            ("ui_controls", Ok(listing())),
            (
                "ui_locate",
                Ok(json!({"x": 160, "y": 80, "width": 30, "height": 24})),
            ),
            ("ui_at_point", Ok(at_point())),
        ]);
        let source = UiaControls::new(host.clone());
        let listed = source.controls().await.unwrap();
        let place = source.locate(&listed[1]).await.unwrap();
        assert_eq!(
            (place.x, place.y, place.width, place.height),
            (160, 80, 30, 24)
        );
        assert!(matches!(
            source.control_at(170, 90).await,
            PointAt::Found(_)
        ));
        let calls = host.calls.lock().unwrap().clone();
        assert_eq!(
            calls,
            vec![
                ("ui_controls".to_string(), json!({})),
                ("ui_locate".to_string(), json!({"id": "c2"})),
                (
                    "ui_at_point".to_string(),
                    json!({"x": 170, "y": 90, "focused": false})
                ),
            ]
        );
    }

    #[tokio::test]
    async fn a_host_that_is_down_or_a_window_that_is_gone_gives_nothing() {
        let down = UiaControls::new(Host::new(vec![]));
        assert!(down.controls().await.is_none());
        assert_eq!(down.control_at(1, 1).await, PointAt::Nothing);
        let gone = UiaControls::new(Host::new(vec![
            ("ui_locate", Err("WindowNotFound")),
            ("ui_at_point", Err("WindowNotFound")),
            ("ui_controls", Err("UIAUnavailable")),
        ]));
        assert!(gone.controls().await.is_none());
        assert_eq!(gone.control_at(1, 1).await, PointAt::Nothing);
        let c = Control {
            path: "c1".into(),
            ..Default::default()
        };
        assert_eq!(gone.locate(&c).await, Err("WindowNotFound".to_string()));
    }

    #[test]
    fn a_window_pointed_at_has_no_name_in_private_mode() {
        let reply = json!({
            "element": {"role": "Window", "name": "Inbox - alice@example.com - Mail"},
            "parent": {"role": "Window", "name": "Inbox - alice@example.com - Mail"},
            "siblings": [
                {"role": "Notification", "name": "New mail from alice"},
                {"role": "Button", "name": "Reply"}
            ],
            "bounds": [10, 10, 100, 40]
        });
        let PointAt::Found(shown) = point_from(&reply, false) else {
            panic!("a control");
        };
        assert!(shown.text.contains("alice@example.com"), "{}", shown.text);
        let PointAt::Found(hidden) = point_from(&reply, true) else {
            panic!("a control");
        };
        assert!(!hidden.text.contains("alice"), "{}", hidden.text);
        assert!(hidden.text.contains("Button: Reply"), "{}", hidden.text);
    }

    #[test]
    fn a_control_sitting_in_the_window_itself_says_so() {
        let reply = json!({
            "app": "mail", "title": "Inbox - alice@example.com - Mail",
            "controls": [
                {"id": "c1", "role": "Button", "name": "Send", "parent": "Inbox - alice@example.com - Mail"},
                {"id": "c2", "role": "Button", "name": "Reply", "parent": "Toolbar"}
            ]
        });
        let controls = controls_from(&reply).unwrap();
        assert!(controls[0].parent_window);
        assert!(!controls[1].parent_window);
    }
}
