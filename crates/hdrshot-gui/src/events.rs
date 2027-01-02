//! What other threads tell the app: one channel for all of it, read once
//! per frame by [`App::receive_events`](crate::App::receive_events).

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use hdrshot_core::Outputs;

use crate::convert::Copied;
use crate::tray::TrayEvent;
use crate::update_ui::UpdateMessage;

pub enum AppEvent {
    /// Files opened in another launch of the app, or from Finder; none
    /// when it was only started again. Either way the window comes to the
    /// front.
    Opened(Vec<PathBuf>),
    /// An image to convert right away: new in the watch folder, a
    /// screenshot set aside, or from "Convert with hdrshot".
    Convert(PathBuf),
    /// A clipboard copy finished.
    Copied(Copied),
    /// Saving a cropped image finished: what it saved, or why it failed.
    Cropped(Result<Outputs, String>),
    Stars(Option<u32>),
    Update(UpdateMessage),
    #[cfg_attr(not(windows), allow(dead_code, reason = "the tray is Windows-only"))]
    Tray(TrayEvent),
}

/// Sends [`AppEvent`]s to the app from any thread and wakes it to read them.
#[derive(Clone)]
pub struct Events {
    sender: Sender<AppEvent>,
    ctx: egui::Context,
}

impl Events {
    pub const fn new(sender: Sender<AppEvent>, ctx: egui::Context) -> Self {
        Self { sender, ctx }
    }

    /// Sends `event`; false once the app is gone.
    pub fn send(&self, event: AppEvent) -> bool {
        let sent = self.sender.send(event).is_ok();
        if sent {
            self.ctx.request_repaint();
        }
        sent
    }

    /// Runs `work` on a thread of its own and sends the event it makes.
    pub fn in_background(&self, work: impl FnOnce() -> AppEvent + Send + 'static) {
        let events = self.clone();
        std::thread::spawn(move || events.send(work()));
    }
}
