//! "Mode Change Pop-up": a short notification with the new listening mode
//! when it changes with the headphones' button or a shortcut, like the Mac
//! app's pop-up. Changes made in the open panel are already in view.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use gpui_kit::*;
use sc_core::ListeningMode;

use crate::headset::Headset;
use crate::settings::Settings;
use crate::{notification, tray};

const SHOWN_FOR: Duration = Duration::from_secs(2);

pub fn start(headset: Entity<Headset>, cx: &mut App) {
    // Each new mode replaces the last one shown, so pressing the button a
    // few times doesn't stack them up. Talking to the notification service
    // can take a moment, so it happens away from the UI.
    let (modes, to_show) = mpsc::channel::<(String, String)>();
    let spawned = thread::Builder::new().name("mode pop-up".into()).spawn(move || {
        let mut shown = 0;
        while let Ok((summary, body)) = to_show.recv() {
            match notification::show(&summary, &body, shown, Some(SHOWN_FOR), true) {
                Ok(id) => shown = id,
                Err(error) => eprintln!("couldn't show the new mode: {error}"),
            }
        }
    });
    if let Err(error) = spawned {
        eprintln!("couldn't start showing mode changes: {error}");
        return;
    }

    // The headset and mode last seen, so connecting doesn't count as a change.
    let mut last: Option<(String, ListeningMode)> = None;
    cx.observe(&headset, move |headset, cx| {
        let headset = headset.read(cx);
        let (Some(name), Some(mode), Some(device)) = (&headset.name, headset.mode, &headset.device) else {
            last = None;
            return;
        };
        let changed = last.as_ref().is_some_and(|(seen, previous)| seen == name && *previous != mode);
        last = Some((name.clone(), mode));
        if !changed || !cx.global::<Settings>().mode_pop_up || tray::is_open(cx) {
            return;
        }
        if let Some(offered) = device.modes.iter().find(|offered| offered.mode == mode) {
            let _ = modes.send((offered.name.to_owned(), format!("{} {}", device.brand.name(), device.model)));
        }
    })
    .detach();
}
