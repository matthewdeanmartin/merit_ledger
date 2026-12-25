//! Reminders, calls to service, events and the screen: what reaches people.
use super::*;

impl App {
    /// Hands new notifications' DMs and emails to the outbox (after the
    /// change that made them was saved).
    pub(super) fn deliver(&self, deliveries: Vec<crate::notify::Delivery>) {
        if deliveries.is_empty() {
            return;
        }
        let Some(outbox) = &self.outbox else {
            return;
        };
        let now = wall().unwrap_or(0);
        for d in &deliveries {
            outbox.send(d, &self.origin, now);
        }
    }

    /// Reminders, the morning's observance notices and "starting soon",
    /// for `now` (UTC seconds). Housekeeping calls it once a minute.
    pub fn run_schedules_at(&self, now: u64) {
        let deliveries = {
            let mut inner = self.lock();
            let mut changed = inner.state.run_reminders(now);
            changed |= inner.state.run_observance_notices(now);
            changed |= inner.state.run_event_reminders(now);
            if changed {
                if let Err(e) = Self::commit(&mut inner) {
                    log::warn!("schedules commit: {}", e.message);
                }
            }
            std::mem::take(&mut inner.state.deliveries)
        };
        self.deliver(deliveries);
    }

    pub(super) fn reminder_list(state: &State, id: u32) -> ReminderList {
        let p = state.person(id);
        let delivery = match p {
            Some(p) if p.email.is_empty() => {
                "Add your email address below to get reminders by email.".into()
            }
            Some(p) if p.email_off => {
                "Reminder emails are off; they still show in your bell.".into()
            }
            Some(p) => format!(
                "Reminders are emailed to {} and show in your bell.",
                p.email
            ),
            None => String::new(),
        };
        ReminderList {
            reminders: p.map(|p| p.reminders.clone()).unwrap_or_default(),
            delivery,
        }
    }

    /// Notifications, reminders, calls to service, events, and the admin's
    /// delivery settings (Sprint 10).
    pub(super) fn route_notify(
        &self,
        req: &Request<'_>,
        reply: &mut Reply<'_>,
    ) -> Result<bool, ApiError> {
        let path = req.path;
        let not_found = |what: &str| ApiError::not_found(format!("No such {what}"));
        let now = || wall().unwrap_or(0);
        // Anything that stamps a time waits for the clock (Sprint 14 audit):
        // a call or an RSVP from 1970 would sort and expire wrongly.
        let stamp = || wall().ok_or_else(crate::ledger::clock_not_set);
        match (req.method, path) {
            ("GET", "/api/v1/me/summary") => {
                let c = self.caller(req)?;
                let (unread, latest) = self.lock().state.summary(c.id);
                reply.wire(req, &Summary { unread, latest });
            }
            ("GET", "/api/v1/me/notifications") => {
                let c = self.caller(req)?;
                let (notifications, unread) = self.lock().state.notifications_of(c.id);
                reply.wire(
                    req,
                    &NotificationList {
                        notifications,
                        unread,
                    },
                );
            }
            ("POST", "/api/v1/me/notifications/read") => {
                let c = self.caller(req)?;
                let body: ReadInput = req.decode()?;
                let list = self.mutate(|inner| {
                    inner.state.mark_read(c.id, body.up_to);
                    let (notifications, unread) = inner.state.notifications_of(c.id);
                    Ok(NotificationList {
                        notifications,
                        unread,
                    })
                })?;
                reply.wire(req, &list);
            }
            ("GET", "/api/v1/me/reminders") => {
                let c = self.caller(req)?;
                let list = Self::reminder_list(&self.lock().state, c.id);
                reply.wire(req, &list);
            }
            ("POST", "/api/v1/me/reminders") => {
                let c = self.caller(req)?;
                let body: ReminderInput = req.decode()?;
                let list = self.mutate(|inner| {
                    inner.state.add_reminder(c.id, &body, stamp()?)?;
                    Ok(Self::reminder_list(&inner.state, c.id))
                })?;
                reply.wire_status(req, 201, &list);
            }
            ("PUT" | "DELETE", _) if path.starts_with("/api/v1/me/reminders/") => {
                let c = self.caller(req)?;
                let id: u32 = Self::id_after(req, "/api/v1/me/reminders")
                    .and_then(|id| id.parse().ok())
                    .ok_or_else(|| not_found("reminder"))?;
                let list = if req.method == "PUT" {
                    let body: ReminderInput = req.decode()?;
                    self.mutate(|inner| {
                        inner.state.update_reminder(c.id, id, &body, stamp()?)?;
                        Ok(Self::reminder_list(&inner.state, c.id))
                    })?
                } else {
                    self.mutate(|inner| {
                        inner.state.delete_reminder(c.id, id)?;
                        Ok(Self::reminder_list(&inner.state, c.id))
                    })?
                };
                reply.wire(req, &list);
            }
            ("GET", "/api/v1/calls") => {
                self.caller(req)?;
                let calls = self.lock().state.recent_calls(now());
                reply.wire(
                    req,
                    &CallList {
                        calls,
                        delivery_notes: Vec::new(),
                    },
                );
            }
            ("POST", "/api/v1/call") => {
                let c = self.caller(req)?;
                let body: CallInput = req.decode()?;
                let room = self.outbox.as_ref().map(|o| o.room());
                let mut delivery_notes = Vec::new();
                let calls = self.mutate(|inner| {
                    inner.state.call_to_service(c.actor(), &body, stamp()?)?;
                    for (channel, label, ready) in [
                        ("dm", "Mastodon DM", self.outbox.as_ref().is_some_and(|o| o.bot_ready())),
                        ("email", "Email", self.outbox.as_ref().is_some_and(|o| o.mail_ready())),
                    ] {
                        let count = inner.state.deliveries.iter().filter(|d| d.channel == channel).count();
                        delivery_notes.push(if count == 0 {
                            format!("{label}: no recipients have this channel enabled with an address. The caller is excluded.")
                        } else if !ready {
                            format!("{label}: not sent; set up this channel in Household → Messages.")
                        } else {
                            format!("{label}: enabled for {count} recipient(s). Check delivery status in Household → Messages.")
                        });
                    }
                    if let Some(room) = room {
                        if inner.state.deliveries.len() > room {
                            return Err(ApiError::new(
                                409,
                                "full",
                                "The board's outbox is full of messages it can't send yet; try again later",
                            ));
                        }
                    }
                    Ok(inner.state.recent_calls(now()))
                })?;
                reply.wire_status(
                    req,
                    201,
                    &CallList {
                        calls,
                        delivery_notes,
                    },
                );
            }
            ("GET", "/api/v1/events") => {
                let c = self.caller(req)?;
                let since = req
                    .param_num::<u64>("since")?
                    .unwrap_or_else(|| now().saturating_sub(86_400));
                let events = self.lock().state.events_for(c.viewer(), since);
                reply.wire(req, &EventList { events });
            }
            ("POST", "/api/v1/events") => {
                let c = self.caller(req)?;
                let body: EventInput = req.decode()?;
                let view = self.mutate(|inner| {
                    let id = inner.state.add_event(c.actor(), &body, stamp()?)?;
                    inner.state.event(c.viewer(), id)
                })?;
                reply.wire_status(req, 201, &view);
            }
            (_, _) if path.starts_with("/api/v1/events/") => {
                let parts = req.rest("/api/v1/events").unwrap_or_default();
                let id: u32 = parts
                    .first()
                    .and_then(|id| id.parse().ok())
                    .ok_or_else(|| not_found("event"))?;
                match (req.method, &parts[1..]) {
                    // Guests without an account: the token is the key.
                    ("GET", ["guest"]) => {
                        let token = req.param("t").unwrap_or_default();
                        let view = self.lock().state.event_for_guest(id, &token)?;
                        reply.wire(req, &view);
                    }
                    ("POST", ["guest-rsvp"]) => {
                        let body: RsvpInput = req.decode()?;
                        let view = self.mutate(|inner| {
                            inner.state.guest_rsvp(id, &body, stamp()?)?;
                            inner.state.event_for_guest(id, &body.token)
                        })?;
                        reply.wire(req, &view);
                    }
                    ("GET", []) => {
                        let c = self.caller(req)?;
                        let view = self.lock().state.event(c.viewer(), id)?;
                        reply.wire(req, &view);
                    }
                    ("PUT", []) => {
                        let c = self.caller(req)?;
                        let body: EventInput = req.decode()?;
                        let view = self.mutate(|inner| {
                            inner.state.update_event(c.actor(), id, &body, stamp()?)?;
                            inner.state.event(c.viewer(), id)
                        })?;
                        reply.wire(req, &view);
                    }
                    ("DELETE", []) => {
                        let c = self.caller(req)?;
                        self.mutate(|inner| inner.state.delete_event(c.actor(), id))?;
                        reply.wire(req, &Done { ok: true });
                    }
                    ("POST", ["cancel"]) => {
                        let c = self.caller(req)?;
                        let view = self.mutate(|inner| {
                            inner.state.cancel_event(c.actor(), id, stamp()?)?;
                            inner.state.event(c.viewer(), id)
                        })?;
                        reply.wire(req, &view);
                    }
                    ("POST", ["rsvp"]) => {
                        let c = self.caller(req)?;
                        let body: RsvpInput = req.decode()?;
                        let view = self.mutate(|inner| {
                            inner.state.rsvp(c.actor(), id, &body, stamp()?)?;
                            inner.state.event(c.viewer(), id)
                        })?;
                        reply.wire(req, &view);
                    }
                    ("POST", ["guests"]) => {
                        let c = self.caller(req)?;
                        let body: GuestInput = req.decode()?;
                        let token = miniframework::session::random_token()
                            .map_err(|_| ApiError::new(500, "no_randomness", "No random source"))?;
                        let view = self.mutate(|inner| {
                            inner.state.add_guest(c.actor(), id, &body.name, token)?;
                            inner.state.event(c.viewer(), id)
                        })?;
                        reply.wire_status(req, 201, &view);
                    }
                    ("DELETE", ["guests", guest]) => {
                        let c = self.caller(req)?;
                        let guest: u32 = guest.parse().map_err(|_| not_found("guest"))?;
                        let view = self.mutate(|inner| {
                            inner.state.remove_guest(c.actor(), id, guest)?;
                            inner.state.event(c.viewer(), id)
                        })?;
                        reply.wire(req, &view);
                    }
                    _ => return Err(not_found("event route")),
                }
            }
            ("GET", "/api/v1/admin/screen") => {
                self.admin(req)?;
                let screen = self.lock().state.screen.clone();
                reply.wire(req, &screen);
            }
            ("PUT", "/api/v1/admin/screen") => {
                self.admin(req)?;
                let body: ScreenSettings = req.decode()?;
                if !(5..=60).contains(&body.brightness) {
                    return Err(ApiError::bad_request("Brightness: 5 to 60 %"));
                }
                let screen = self.mutate(|inner| {
                    // The last touch is the board's to say.
                    let last_touch = std::mem::take(&mut inner.state.screen.last_touch);
                    inner.state.screen = ScreenSettings {
                        last_touch,
                        ..body.clone()
                    };
                    Ok(inner.state.screen.clone())
                })?;
                reply.wire(req, &screen);
            }
            // The screen as a picture (the desktop has no screen; the board
            // shows the same thing). `?page=` picks a card of the rotation.
            ("GET", "/api/v1/display/frame.bmp") => {
                self.caller(req)?;
                let page = req.param_num::<usize>("page")?.unwrap_or(0);
                let (cards, _) = self.screen(now());
                let pages = cards.len();
                let card = cards
                    .into_iter()
                    .nth(page.min(pages.saturating_sub(1)))
                    .ok_or_else(|| ApiError::not_found("Nothing to show"))?;
                let ctx = crate::screen::Context {
                    name: self
                        .origin
                        .trim_start_matches("https://")
                        .trim_start_matches("http://")
                        .into(),
                    page,
                    pages,
                };
                let mut bmp = Vec::new();
                std::io::Read::read_to_end(
                    &mut crate::screen::BmpStream::new(crate::screen::Frame::new(card, ctx)),
                    &mut bmp,
                )
                .map_err(|e| ApiError::new(500, "render", e.to_string()))?;
                reply.owned(200, "image/bmp", bmp);
            }
            ("GET", "/api/v1/admin/delivery") => {
                self.admin(req)?;
                reply.wire(req, &self.delivery_view());
            }
            ("POST", "/api/v1/admin/bot") => {
                self.admin(req)?;
                let body: BotSetup = req.decode()?;
                let setup = crate::outbound::setup_from(&body)?;
                self.outbox()?.begin_setup(setup)?;
                reply.wire_status(req, 202, &self.delivery_view());
            }
            ("DELETE", "/api/v1/admin/bot") => {
                self.admin(req)?;
                self.outbox()?.remove_bot();
                reply.wire(req, &self.delivery_view());
            }
            ("POST", "/api/v1/admin/mail") => {
                self.admin(req)?;
                let body: MailSetupInput = req.decode()?;
                self.outbox()?
                    .begin_mail_setup(crate::outbound::MailSetup {
                        api_key: body.api_key,
                        sender_email: body.sender_email,
                        built_in: false,
                    })?;
                reply.wire_status(req, 202, &self.delivery_view());
            }
            ("DELETE", "/api/v1/admin/mail") => {
                self.admin(req)?;
                self.outbox()?.remove_mail();
                reply.wire(req, &self.delivery_view());
            }
            ("POST", "/api/v1/admin/delivery/test") => {
                let c = self.admin(req)?;
                let body: DeliveryTest = req.decode()?;
                let outbox = self.outbox()?;
                let me = self
                    .lock()
                    .state
                    .person(c.id)
                    .cloned()
                    .ok_or_else(|| not_found("person"))?;
                let d = match body.kind.as_str() {
                    "dm" if me.mastodon.is_empty() => {
                        return Err(ApiError::bad_request("Add your Mastodon handle on your settings page first"))
                    }
                    "dm" => crate::notify::Delivery {
                        channel: "dm",
                        to: me.mastodon.clone(),
                        name: me.display_name.clone(),
                        subject: String::new(),
                        text: "This is Merit Ledger's test message. Notifications will come like this.".into(),
                        link: "/".into(),
                    },
                    "email" if me.email.is_empty() => {
                        return Err(ApiError::bad_request("Add your email address on your settings page first"))
                    }
                    "email" => crate::notify::Delivery {
                        channel: "email",
                        to: me.email.clone(),
                        name: me.display_name.clone(),
                        subject: "Merit Ledger test email".into(),
                        text: format!("{},\n\nThis is Merit Ledger's test email. Reminders will come like this.", me.display_name),
                        link: "/".into(),
                    },
                    _ => return Err(ApiError::bad_request("kind: dm or email")),
                };
                if !outbox.send(&d, &self.origin, now()) {
                    return Err(ApiError::new(
                        409,
                        "not_ready",
                        "That channel isn't set up yet, or the outbox is full",
                    ));
                }
                reply.wire_status(req, 202, &self.delivery_view());
            }
            ("POST", _) if path.starts_with("/api/v1/admin/delivery/retry/") => {
                self.admin(req)?;
                let id: u32 = Self::id_after(req, "/api/v1/admin/delivery/retry")
                    .and_then(|id| id.parse().ok())
                    .ok_or_else(|| not_found("delivery"))?;
                self.outbox()?.retry(id)?;
                reply.wire(req, &self.delivery_view());
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// What the board's screen shows now, and how to drive it (the
    /// brightness already lowered at night).
    pub fn screen(&self, now: u64) -> (Vec<crate::screen::Card>, ScreenSettings) {
        let inner = self.lock();
        let mut settings = inner.state.screen.clone();
        if now != 0 && inner.state.screen_night(now) {
            settings.brightness = settings.brightness.min(5);
        }
        (inner.state.screen_cards(now), settings)
    }

    pub(super) fn outbox(&self) -> Result<&Arc<crate::outbound::Outbox>, ApiError> {
        self.outbox
            .as_ref()
            .ok_or_else(|| ApiError::new(409, "no_outbox", "This build sends no messages"))
    }

    pub(super) fn delivery_view(&self) -> DeliveryView {
        self.outbox.as_ref().map(|o| o.view()).unwrap_or_default()
    }

    /// `GET /cal/event/<id>.ics[?t=token]`: one event, for its people.
    pub(super) fn event_ics(
        &self,
        req: &Request<'_>,
        reply: &mut Reply<'_>,
    ) -> Result<(), ApiError> {
        let id: u32 = req
            .path
            .strip_prefix("/cal/event/")
            .and_then(|p| p.strip_suffix(".ics"))
            .and_then(|p| p.parse().ok())
            .ok_or_else(|| ApiError::not_found("No such event"))?;
        let viewer = self.viewer(req);
        let token = req.param("t").unwrap_or_default();
        let inner = self.lock();
        let allowed = inner.state.event(viewer, id).is_ok()
            || inner.state.event_for_guest(id, &token).is_ok();
        let e = inner
            .state
            .events
            .iter()
            .find(|e| e.id == id && allowed)
            .ok_or_else(|| ApiError::not_found("No such event"))?;
        let body = crate::events::ics(e, &self.origin);
        reply.owned(200, "text/calendar; charset=utf-8", body.into_bytes());
        reply.header(
            "Content-Disposition",
            format!("attachment; filename=\"event-{id}.ics\""),
        );
        Ok(())
    }
}
