//! "Low Battery Alerts": a notification when the headset's battery runs low.
//! [`LowBattery`] decides when.

use std::thread;

use gpui_kit::*;
use sc_core::LowBattery;

use crate::headset::Headset;
use crate::notification;
use crate::settings::Settings;

pub fn start(headset: Entity<Headset>, cx: &mut App) {
    let mut low = LowBattery::default();
    // Which headset `low` is about: another one starts afresh.
    let mut watching: Option<String> = None;
    cx.observe(&headset, move |headset, cx| {
        let headset = headset.read(cx);
        if headset.name.is_some() && headset.name != watching {
            watching.clone_from(&headset.name);
            low = LowBattery::default();
        }
        // Earbuds: the emptier one that isn't charging.
        let earbuds = [headset.left_battery, headset.right_battery].into_iter().flatten().filter(|b| !b.charging);
        let battery = headset.battery.or_else(|| earbuds.min_by_key(|b| b.level));
        let (Some(battery), Some(device)) = (battery, &headset.device) else { return };
        if !low.update(battery) || !cx.global::<Settings>().low_battery_alerts {
            return;
        }
        let body = format!("{} {} has {}% left.", device.brand.name(), device.model, battery.level);
        // Talking to the notification service can take a moment.
        let _ = thread::Builder::new().name("notification".into()).spawn(move || {
            if let Err(error) = notification::show("Your headphones' battery is low", &body, 0, None, false) {
                eprintln!("couldn't show a notification: {error}");
            }
        });
    })
    .detach();
}
