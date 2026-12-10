//! Desktop notifications, through org.freedesktop.Notifications, which
//! GNOME, KDE, mako and the rest provide.

use std::time::Duration;

/// Shows a notification, in place of the one with the ID `replaces` (0 for
/// none), for `timeout` or as long as the server decides. Returns its ID. A
/// `transient` one stays out of the notification history.
#[cfg(target_os = "linux")]
pub fn show(
    summary: &str,
    body: &str,
    replaces: u32,
    timeout: Option<Duration>,
    transient: bool,
) -> Result<u32, dbus::Error> {
    use dbus::arg::{PropMap, RefArg, Variant};
    use dbus::blocking::Connection;

    let session = Connection::new_session()?;
    let notifications =
        session.with_proxy("org.freedesktop.Notifications", "/org/freedesktop/Notifications", Duration::from_secs(5));
    let mut hints = PropMap::new();
    if transient {
        hints.insert("transient".into(), Variant(Box::new(true) as Box<dyn RefArg>));
    }
    // -1 lets the server choose how long.
    let timeout = timeout.map_or(-1, |timeout| i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX));
    // App name, ID to replace, icon, summary, body, actions, hints and timeout.
    let (id,): (u32,) = notifications.method_call(
        "org.freedesktop.Notifications",
        "Notify",
        ("Sound Connect", replaces, "sound-connect", summary, body, Vec::<&str>::new(), hints, timeout),
    )?;
    Ok(id)
}

/// The Mac has its own app; this build of the panel is for trying it out.
#[cfg(not(target_os = "linux"))]
pub fn show(
    summary: &str,
    body: &str,
    _replaces: u32,
    _timeout: Option<Duration>,
    _transient: bool,
) -> Result<u32, std::convert::Infallible> {
    eprintln!("{summary} {body}");
    Ok(0)
}
