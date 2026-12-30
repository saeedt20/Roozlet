//! Optional reminders, over the local session bus on Linux.

use crate::{
    app::App,
    calendar::jalali,
    personal::{Item, Occurrence, Status},
};
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use gtk::glib;
#[cfg(unix)]
use gtk::{gio, glib::variant::ToVariant};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

#[cfg(unix)]
const SERVICE: &str = "org.freedesktop.Notifications";
#[cfg(unix)]
const PATH: &str = "/org/freedesktop/Notifications";
/// Windows does not say which notification was clicked, so only the latest day is kept.
#[cfg(windows)]
const LATEST: u32 = 0;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    id: String,
    day: NaiveDate,
    time: NaiveTime,
    anchor: NaiveDate,
    repeat: String,
}

impl From<&Occurrence> for Key {
    fn from(occurrence: &Occurrence) -> Self {
        let item = &occurrence.item;
        Self {
            id: item.id.clone(),
            day: occurrence.day,
            time: item.time,
            anchor: item.day,
            repeat: item.repeat.clone(),
        }
    }
}

#[derive(Default)]
struct History {
    sent: HashMap<Key, DateTime<Utc>>,
    retry: HashMap<Key, DateTime<Utc>>,
}

impl History {
    fn prune(&mut self, now: DateTime<Utc>) {
        let cutoff = now - Duration::hours(25);
        self.sent.retain(|_, value| *value >= cutoff);
        self.retry.retain(|_, value| *value >= cutoff);
    }

    fn eligible(&self, key: &Key, now: DateTime<Utc>) -> bool {
        !self.sent.contains_key(key) && self.retry.get(key).is_none_or(|time| *time <= now)
    }

    fn complete(&mut self, key: Key, now: DateTime<Utc>, success: bool) {
        if success {
            self.retry.remove(&key);
            self.sent.insert(key, now);
        } else {
            self.retry.insert(key, now + Duration::minutes(2));
        }
    }
}

#[derive(Default)]
pub struct Notifier {
    history: RefCell<History>,
    task: RefCell<Option<glib::JoinHandle<()>>>,
    queued_test: Cell<bool>,
    #[cfg(unix)]
    connection: RefCell<Option<(gio::DBusConnection, gio::SignalSubscriptionId)>>,
    targets: RefCell<BTreeMap<u32, NaiveDate>>,
}

impl Notifier {
    pub fn tick(&self, app: &Rc<App>) {
        if self.task.borrow().is_some() || !app.config.borrow().personal.notifications_enabled {
            return;
        }
        let now = Utc::now();
        let due = app
            .personal
            .borrow()
            .as_ref()
            .map(|store| store.due(now, &app.config.borrow().timezone))
            .transpose();
        let due = match due {
            Ok(entries) => entries.unwrap_or_default(),
            Err(error) => {
                app.personal_failed(&error);
                return;
            }
        };
        let mut history = self.history.borrow_mut();
        history.prune(now);
        let batch: Vec<_> = due
            .into_iter()
            .filter(|entry| history.eligible(&Key::from(entry), now))
            .take(5)
            .collect();
        if !batch.is_empty() {
            self.start(app, batch, false);
        }
    }

    pub fn test(&self, app: &Rc<App>) {
        if !app.config.borrow().personal.notifications_enabled {
            return;
        }
        if self.task.borrow().is_some() {
            self.queued_test.set(true);
            return;
        }
        let day = app.today.get();
        let mut item = Item::new(day);
        item.title = "Roozlet".into();
        item.body = app.locale().t("test_notification_body").into();
        self.start(
            app,
            vec![Occurrence {
                item,
                day,
                status: Status::default(),
            }],
            true,
        );
    }

    fn start(&self, app: &Rc<App>, batch: Vec<Occurrence>, test: bool) {
        let weak = Rc::downgrade(app);
        let task = glib::MainContext::default().spawn_local(async move {
            let Some(app) = weak.upgrade() else {
                return;
            };
            Self::dispatch(&app, batch, test).await;
            app.notifier.task.borrow_mut().take();
            if app.notifier.queued_test.replace(false) {
                app.notifier.test(&app);
            }
        });
        self.task.replace(Some(task));
    }

    async fn dispatch(app: &Rc<App>, batch: Vec<Occurrence>, test: bool) {
        let service = Self::service(app).await;
        for occurrence in batch {
            if !app.config.borrow().personal.notifications_enabled {
                break;
            }
            if !test && !still_eligible(app, &occurrence) {
                continue;
            }
            let id = Self::send(app, &service, &occurrence, test).await;
            let success = id.is_some();
            if let Some(id) = id {
                let mut targets = app.notifier.targets.borrow_mut();
                targets.insert(id, occurrence.day);
                if targets.len() > 500 {
                    targets.pop_first();
                }
            }
            app.notification_available.set(Some(success));
            if !test {
                app.notifier.history.borrow_mut().complete(
                    Key::from(&occurrence),
                    Utc::now(),
                    success,
                );
                if success {
                    let result = app
                        .personal
                        .borrow_mut()
                        .as_mut()
                        .map(|store| store.mark_delivered(&occurrence));
                    if let Some(Err(error)) = result {
                        app.personal_failed(&error);
                    }
                }
            }
            app.shell.update_personal_status(app);
        }
    }

    /// The notification service and what it can do.
    #[cfg(unix)]
    async fn service(app: &Rc<App>) -> Option<(gio::DBusConnection, Vec<String>)> {
        let connection = Self::connect(app).await?;
        let capabilities = call(&connection, "GetCapabilities", None, "(as)")
            .await
            .ok()?
            .get::<(Vec<String>,)>()?
            .0;
        Some((connection, capabilities))
    }

    #[cfg(unix)]
    async fn send(
        app: &App,
        service: &Option<(gio::DBusConnection, Vec<String>)>,
        occurrence: &Occurrence,
        test: bool,
    ) -> Option<u32> {
        let (connection, capabilities) = service.as_ref()?;
        let params = payload(app, occurrence, capabilities, test);
        let result = call(connection, "Notify", Some(&params), "(u)")
            .await
            .ok()?;
        Some(result.get::<(u32,)>()?.0)
    }

    #[cfg(windows)]
    async fn service(app: &Rc<App>) {
        use crate::windows::{on_click, Click};
        let weak = Rc::downgrade(app);
        on_click(move |click| {
            let Some(app) = weak.upgrade() else {
                return;
            };
            let day = app.notifier.targets.borrow().get(&LATEST).copied();
            match (click, day) {
                (Click::Notification, Some(day)) => app.select(day, false),
                _ => app.show(app.shell.active()),
            }
        });
    }

    #[cfg(windows)]
    async fn send(app: &App, _: &(), occurrence: &Occurrence, test: bool) -> Option<u32> {
        let (title, body) = text(app, occurrence, test);
        crate::windows::notify(&title, &body).then_some(LATEST)
    }

    #[cfg(unix)]
    async fn connect(app: &Rc<App>) -> Option<gio::DBusConnection> {
        if let Some((connection, _)) = app.notifier.connection.borrow().as_ref() {
            if !connection.is_closed() {
                return Some(connection.clone());
            }
        }
        let connection = gio::bus_get_future(gio::BusType::Session).await.ok()?;
        let weak = Rc::downgrade(app);
        let subscription = connection.signal_subscribe(
            Some(SERVICE),
            Some(SERVICE),
            None,
            Some(PATH),
            None,
            gio::DBusSignalFlags::NONE,
            move |_, _, _, _, name, params| {
                let Some(app) = weak.upgrade() else {
                    return;
                };
                if name == "ActionInvoked" {
                    if let Some((id, action)) = params.get::<(u32, String)>() {
                        let day = app.notifier.targets.borrow().get(&id).copied();
                        if let (Some(day), "default") = (day, action.as_str()) {
                            app.select(day, false);
                        }
                    }
                } else if name == "NotificationClosed" {
                    if let Some((id, _)) = params.get::<(u32, u32)>() {
                        app.notifier.targets.borrow_mut().remove(&id);
                    }
                }
            },
        );
        if let Some((old, subscription)) = app
            .notifier
            .connection
            .replace(Some((connection.clone(), subscription)))
        {
            old.signal_unsubscribe(subscription);
        }
        Some(connection)
    }

    pub fn close(&self) {
        if let Some(task) = self.task.borrow_mut().take() {
            task.abort();
        }
        #[cfg(unix)]
        if let Some((connection, subscription)) = self.connection.borrow_mut().take() {
            connection.signal_unsubscribe(subscription);
        }
        #[cfg(windows)]
        crate::windows::remove_icon();
        self.targets.borrow_mut().clear();
    }
}

fn still_eligible(app: &App, occurrence: &Occurrence) -> bool {
    let result = app
        .personal
        .borrow()
        .as_ref()
        .map(|store| store.eligible(occurrence));
    match result {
        Some(Ok(eligible)) => eligible,
        Some(Err(error)) => {
            app.personal_failed(&error);
            false
        }
        None => false,
    }
}

#[cfg(unix)]
async fn call(
    connection: &gio::DBusConnection,
    method: &str,
    parameters: Option<&glib::Variant>,
    result_type: &str,
) -> Result<glib::Variant, glib::Error> {
    connection
        .call_future(
            Some(SERVICE),
            PATH,
            SERVICE,
            method,
            parameters,
            Some(glib::VariantTy::new(result_type).expect("notification response signature")),
            gio::DBusCallFlags::NONE,
            3_000,
        )
        .await
}

/// The title and text to show for an occurrence.
fn text(app: &App, occurrence: &Occurrence, test: bool) -> (String, String) {
    let loc = app.locale();
    let item = &occurrence.item;
    let mut body = if test {
        String::new()
    } else {
        let day = jalali(occurrence.day).expect("supported reminder day");
        loc.number(format!(
            "{}/{}/{} · {}\n",
            day.year,
            day.month,
            day.day,
            item.time_text()
        ))
    };
    body.extend(item.body.chars().take(300));
    let title = item
        .title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(120)
        .collect();
    (title, body)
}

#[cfg(unix)]
fn payload(
    app: &App,
    occurrence: &Occurrence,
    capabilities: &[String],
    test: bool,
) -> glib::Variant {
    let (summary, mut body) = text(app, occurrence, test);
    if capabilities
        .iter()
        .any(|capability| capability == "body-markup")
    {
        body = glib::markup_escape_text(body.trim_end()).into();
    }
    let actions = if capabilities
        .iter()
        .any(|capability| capability == "actions")
    {
        vec!["default", app.locale().t("open")]
    } else {
        Vec::new()
    };
    let hints = HashMap::from([
        ("desktop-entry", "rooz".to_variant()),
        ("urgency", 1u8.to_variant()),
    ]);
    (
        "Roozlet", 0u32, "rooz", summary, body, actions, hints, -1i32,
    )
        .to_variant()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_deliveries_retry_after_two_minutes_and_success_suppresses_repeats() {
        let now = Utc::now();
        let day = NaiveDate::from_ymd_opt(2026, 10, 10).unwrap();
        let mut item = Item::new(day);
        item.id = "entry".into();
        let key = Key::from(&Occurrence {
            item,
            day,
            status: Status::default(),
        });
        let mut history = History::default();
        assert!(history.eligible(&key, now));
        history.complete(key.clone(), now, false);
        assert!(!history.eligible(&key, now + Duration::seconds(119)));
        let retry = now + Duration::minutes(2);
        assert!(history.eligible(&key, retry));
        history.complete(key.clone(), retry, true);
        assert!(!history.eligible(&key, retry + Duration::hours(24)));
        history.prune(retry + Duration::hours(26));
        assert!(history.eligible(&key, retry + Duration::hours(26)));
    }
}
