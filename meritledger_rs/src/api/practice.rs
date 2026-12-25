//! Practices, entries, posts and texts (`route_practice`), and the bodies of
//! long documents kept on the SD card.
use super::*;

impl App {
    /// Practice routes (Sprint 3), or `Ok(false)` when `path` isn't one.
    pub(super) fn route_practice(
        &self,
        req: &Request<'_>,
        reply: &mut Reply<'_>,
    ) -> Result<bool, ApiError> {
        let path = req.path;
        match (req.method, path) {
            // Open to visitors (owner, 2026-10-21): the dharma side of the
            // board reads without an account; writing needs one.
            ("GET", "/api/v1/kinds") => {
                let id = self.viewer(req).id;
                reply.wire(
                    req,
                    &KindList {
                        kinds: self.lock().state.kinds_for(id),
                    },
                );
            }
            ("POST", "/api/v1/kinds") => {
                let c = self.caller(req)?;
                let body: KindInput = req.decode()?;
                let kinds = self.mutate(|inner| {
                    inner.state.add_kind(c.actor(), &body)?;
                    Ok(inner.state.kinds_for(c.id))
                })?;
                reply.wire_status(req, 201, &KindList { kinds });
            }
            ("PATCH", _) if path.starts_with("/api/v1/kinds/") => {
                let c = self.caller(req)?;
                let key = Self::id_after(req, "/api/v1/kinds")
                    .ok_or_else(|| ApiError::not_found("No such practice"))?;
                let body: KindUpdate = req.decode()?;
                let kinds = self.mutate(|inner| {
                    inner.state.update_kind(c.actor(), &key, &body)?;
                    Ok(inner.state.kinds_for(c.id))
                })?;
                reply.wire(req, &KindList { kinds });
            }
            ("GET", "/api/v1/timezones") => {
                let zones = crate::zones::ZONES
                    .iter()
                    .map(|(id, label, _)| ZoneView {
                        id: (*id).into(),
                        label: (*label).into(),
                    })
                    .collect();
                reply.wire(req, &ZoneList { zones });
            }
            ("GET", "/api/v1/calendar") => {
                // Public. The viewer's own calendar, or `?system=`.
                let viewer = self.viewer(req);
                let inner = self.lock();
                let system = match req.param("system") {
                    Some(s) => crate::calendar::System::parse(&s).ok_or_else(|| {
                        ApiError::bad_request("system: chinese, theravada, japanese or none")
                    })?,
                    None if viewer.id != 0 => inner.state.calendar_of(viewer.id),
                    None => inner.state.household_calendar(),
                };
                let date = |name: &str| -> Result<Option<Date>, ApiError> {
                    req.param(name)
                        .map(|d| {
                            Date::parse(&d)
                                .ok_or_else(|| ApiError::bad_request("Dates look like 2026-10-18"))
                        })
                        .transpose()
                };
                let today = inner.state.today(wall());
                let from = date("from")?
                    .or(today.map(|t| Date { day: 1, ..t }))
                    .ok_or_else(|| {
                        ApiError::bad_request("Give ?from= and ?to= (the clock isn't set)")
                    })?;
                let to = date("to")?.unwrap_or(from.add_days(41));
                if to < from || to.days() - from.days() > 120 {
                    return Err(ApiError::bad_request("A calendar range is 1 to 120 days"));
                }
                let view = crate::calendar::calendar_view(
                    system,
                    inner.state.calendar_options(),
                    &inner.state.tz,
                    from,
                    to,
                );
                reply.wire(req, &view);
            }
            ("GET", "/api/v1/timers") => {
                let id = self.viewer(req).id;
                let timers = self.lock().state.timers_for(id);
                reply.wire(req, &TimerList { timers });
            }
            ("POST", "/api/v1/timers") => {
                let c = self.caller(req)?;
                let body: TimerInput = req.decode()?;
                let timers = self.mutate(|inner| {
                    inner.state.add_timer(c.actor(), &body)?;
                    Ok(inner.state.timers_for(c.id))
                })?;
                reply.wire_status(req, 201, &TimerList { timers });
            }
            ("PUT", _) if path.starts_with("/api/v1/timers/") => {
                let c = self.caller(req)?;
                let key = Self::id_after(req, "/api/v1/timers")
                    .ok_or_else(|| ApiError::not_found("No such timer"))?;
                let body: TimerInput = req.decode()?;
                let timers = self.mutate(|inner| {
                    inner.state.replace_timer(c.actor(), &key, &body)?;
                    Ok(inner.state.timers_for(c.id))
                })?;
                reply.wire(req, &TimerList { timers });
            }
            ("PUT", "/api/v1/me/pins") => {
                let c = self.caller(req)?;
                let body: PinsInput = req.decode()?;
                let kinds = self.mutate(|inner| {
                    inner.state.set_pins(c.id, &body.kinds)?;
                    Ok(inner.state.kinds_for(c.id))
                })?;
                reply.wire(req, &KindList { kinds });
            }
            ("GET", "/api/v1/today") => {
                let c = self.caller(req)?;
                let person = req
                    .param_num::<u32>("person")?
                    .filter(|p| *p != 0)
                    .unwrap_or(c.id);
                let today = self.lock().state.today_view(c.viewer(), person, wall())?;
                reply.wire(req, &today);
            }
            ("POST", "/api/v1/entries") => {
                let c = self.caller(req)?;
                let body: EntryInput = req.decode()?;
                let today = self.mutate(|inner| {
                    let id = inner.state.record(c.actor(), &body, wall())?;
                    let person = inner
                        .state
                        .entries
                        .iter()
                        .find(|e| e.id == id)
                        .map_or(c.id, |e| e.person);
                    inner.state.today_view(c.viewer(), person, wall())
                })?;
                reply.wire_status(req, 201, &today);
            }
            (method @ ("PATCH" | "DELETE"), _) if path.starts_with("/api/v1/entries/") => {
                let c = self.caller(req)?;
                let id: u32 = Self::id_after(req, "/api/v1/entries")
                    .and_then(|id| id.parse().ok())
                    .ok_or_else(|| ApiError::not_found("No such entry"))?;
                let body: Option<EntryUpdate> = if method == "PATCH" {
                    Some(req.decode()?)
                } else {
                    None
                };
                let today = self.mutate(|inner| {
                    let person = inner
                        .state
                        .entries
                        .iter()
                        .find(|e| e.id == id)
                        .map_or(c.id, |e| e.person);
                    match &body {
                        Some(change) => inner.state.update_entry(c.viewer(), id, change, wall())?,
                        None => inner.state.delete_entry(c.viewer(), id)?,
                    }
                    inner.state.today_view(c.viewer(), person, wall())
                })?;
                reply.wire(req, &today);
            }
            ("GET", _) if path.starts_with("/api/v1/people/") && path.ends_with("/profile") => {
                // Public: anyone on the Wi-Fi sees what isn't private.
                let viewer = self.viewer(req);
                let person: u32 = match req.rest("/api/v1/people").as_deref() {
                    Some([id, "profile"]) => id.parse().ok(),
                    _ => None,
                }
                .ok_or_else(|| ApiError::not_found("No such person"))?;
                let profile = self.lock().state.profile(viewer, person, wall())?;
                reply.wire(req, &profile);
            }
            ("GET", "/api/v1/feed") => {
                let viewer = self.viewer(req);
                let offset = req.param_num::<usize>("offset")?.unwrap_or(0);
                let limit = req.param_num::<usize>("limit")?.unwrap_or(30).clamp(1, 100);
                let feed = self.lock().state.feed(viewer, offset, limit);
                reply.wire(req, &feed);
            }
            ("POST", _) if path.starts_with("/api/v1/entries/") && path.ends_with("/rejoice") => {
                let c = self.caller(req)?;
                let id: u32 = match req.rest("/api/v1/entries").as_deref() {
                    Some([id, "rejoice"]) => id.parse().ok(),
                    _ => None,
                }
                .ok_or_else(|| ApiError::not_found("No such entry"))?;
                let view = self.mutate(|inner| {
                    inner.state.rejoice(c.actor(), id, wall())?;
                    let entry = inner
                        .state
                        .entries
                        .iter()
                        .find(|e| e.id == id)
                        .ok_or_else(|| ApiError::not_found("No such entry"))?;
                    inner
                        .state
                        .entry_view(c.viewer(), entry)
                        .ok_or_else(|| ApiError::not_found("No such entry"))
                })?;
                reply.wire(req, &view);
            }
            ("GET", _) if path.starts_with("/api/v1/people/") && path.ends_with("/entries") => {
                // Public, like profiles: private entries only to their person
                // and admins.
                let viewer = self.viewer(req);
                let person: u32 = match req.rest("/api/v1/people").as_deref() {
                    Some([id, "entries"]) => id.parse().ok(),
                    _ => None,
                }
                .ok_or_else(|| ApiError::not_found("No such person"))?;
                let inner = self.lock();
                let today = inner.state.today(wall());
                let date = |name: &str, fallback: Option<Date>| -> Result<Date, ApiError> {
                    match req.param(name) {
                        Some(d) => Date::parse(&d)
                            .ok_or_else(|| ApiError::bad_request("Dates look like 2026-10-18")),
                        None => fallback.ok_or_else(|| {
                            ApiError::bad_request(format!("Give ?{name}= (the clock is not set)"))
                        }),
                    }
                };
                let to = date("to", today)?;
                let from = date("from", Some(to.add_days(-29)))?;
                let limit = req.param_num::<usize>("limit")?.unwrap_or(200).min(1000);
                let entries = if inner.state.journaled && from.days() < inner.state.window_start {
                    // Before the window: read the journal back.
                    let all = transfer::entries_of(
                        &inner.state,
                        inner.journal.as_ref(),
                        person,
                        Some((from, to)),
                    )
                    .map_err(|e| {
                        log::error!("reading the journal: {e}");
                        ApiError::new(500, "storage_failed", "Could not read the SD card")
                    })?;
                    inner.state.views_of(&all, viewer, person, from, to, limit)
                } else {
                    inner.state.entries_for(viewer, person, from, to, limit)
                };
                reply.wire(req, &EntryList { entries });
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// A post's markdown, from the card or the snapshot.
    pub(super) fn post_body(sd: &Sd, post: &StoredPost) -> String {
        if !post.on_card {
            return post.body.clone();
        }
        match sd.read(&format!("{POSTS_DIR}/{}.md", post.id)) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) => {
                log::warn!("post {}: {e}", post.id);
                "*(This post's text is on the SD card, which isn't readable right now.)*".into()
            }
        }
    }

    /// A household text's markdown, from the card or the snapshot.
    pub(super) fn text_body(sd: &Sd, text: &StoredText) -> String {
        if !text.on_card {
            return text.body.clone();
        }
        match sd.read(&format!("{TEXTS_DIR}/{}.md", text.id)) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) => {
                log::warn!("text {}: {e}", text.id);
                "*(This text is on the SD card, which isn't readable right now.)*".into()
            }
        }
    }

    /// Writes a body to `dir/<id>.md` when it belongs on the card.
    pub(super) fn write_body(&self, dir: &str, write: vows::BodyWrite) -> Result<(), ApiError> {
        if let vows::BodyWrite::Card { id, body } = write {
            self.sd
                .write_file(&format!("{dir}/{id}.md"), body.as_bytes())
                .map_err(|e| {
                    log::error!("writing {dir}/{id}.md: {e}");
                    ApiError::new(
                        500,
                        "storage_failed",
                        "Could not save to the SD card; nothing changed",
                    )
                })?;
        }
        Ok(())
    }

    pub(super) fn remove_bodies(&self, dir: &str, ids: &[u32]) {
        for id in ids {
            if let Err(e) = self.sd.remove(&format!("{dir}/{id}.md")) {
                log::warn!("removing {dir}/{id}.md: {e}");
            }
        }
    }

    /// Imported posts and texts arrive with their bodies: move them to the card.
    pub(super) fn spill_bodies(&self, state: &mut State) -> Result<(), ApiError> {
        if !self.sd.present() {
            return Ok(());
        }
        for post in state
            .posts
            .iter_mut()
            .filter(|p| !p.on_card && !p.body.is_empty())
        {
            let body = std::mem::take(&mut post.body);
            post.on_card = true;
            self.write_body(POSTS_DIR, vows::BodyWrite::Card { id: post.id, body })?;
        }
        for text in state
            .texts
            .iter_mut()
            .filter(|t| !t.on_card && !t.body.is_empty())
        {
            let body = std::mem::take(&mut text.body);
            text.on_card = true;
            self.write_body(TEXTS_DIR, vows::BodyWrite::Card { id: text.id, body })?;
        }
        Ok(())
    }

    pub(super) fn bodies(
        &self,
    ) -> (
        impl Fn(&StoredPost) -> String + '_,
        impl Fn(&StoredText) -> String + '_,
    ) {
        (
            move |p: &StoredPost| Self::post_body(&self.sd, p),
            move |t: &StoredText| Self::text_body(&self.sd, t),
        )
    }

    /// Household texts and built practices (Sprint 8). Reading is public
    /// (readers at a group practice needn't sign in); private practices
    /// are their builder's.
    pub(super) fn route_practice_docs(
        &self,
        req: &Request<'_>,
        reply: &mut Reply<'_>,
    ) -> Result<bool, ApiError> {
        let path = req.path;
        let not_found = |what: &str| ApiError::not_found(format!("No such {what}"));
        match (req.method, path) {
            ("GET", "/api/v1/texts") => {
                let viewer = self.viewer(req);
                let texts = self.lock().state.texts_for(viewer);
                reply.wire(req, &TextList { texts });
            }
            ("POST", "/api/v1/texts") => {
                let c = self.caller(req)?;
                let body: TextInput = req.decode()?;
                let card = self.sd.present();
                let texts = self.mutate(|inner| {
                    let (_, write) = inner.state.add_text(c.actor(), &body, card, wall())?;
                    self.write_body(TEXTS_DIR, write)?;
                    Ok(inner.state.texts_for(c.viewer()))
                })?;
                reply.wire_status(req, 201, &TextList { texts });
            }
            (_, _) if path.starts_with("/api/v1/texts/") => {
                let id = Self::id_after(req, "/api/v1/texts")
                    .and_then(|id| crate::practice_docs::household_id(&id))
                    .ok_or_else(|| not_found("text"))?;
                match req.method {
                    "GET" => {
                        let viewer = self.viewer(req);
                        let view = self
                            .lock()
                            .state
                            .text_with_body(viewer, id, &|t| Self::text_body(&self.sd, t))?;
                        reply.wire(req, &view);
                    }
                    "PUT" => {
                        let c = self.caller(req)?;
                        let body: TextInput = req.decode()?;
                        let card = self.sd.present();
                        let view = self.mutate(|inner| {
                            let write = inner.state.update_text(c.actor(), id, &body, card)?;
                            self.write_body(TEXTS_DIR, write)?;
                            inner
                                .state
                                .text_with_body(c.viewer(), id, &|t| Self::text_body(&self.sd, t))
                        })?;
                        reply.wire(req, &view);
                    }
                    "DELETE" => {
                        let c = self.caller(req)?;
                        let (on_card, texts) = self.mutate(|inner| {
                            let on_card = inner.state.delete_text(c.actor(), id)?;
                            Ok((on_card, inner.state.texts_for(c.viewer())))
                        })?;
                        if on_card {
                            self.remove_bodies(TEXTS_DIR, &[id]);
                        }
                        reply.wire(req, &TextList { texts });
                    }
                    _ => return Err(not_found("text route")),
                }
            }
            ("GET", "/api/v1/practices") => {
                let viewer = self.viewer(req);
                let practices = self.lock().state.practices_for(viewer);
                reply.wire(req, &PracticeList { practices });
            }
            ("POST", "/api/v1/practices") => {
                let c = self.caller(req)?;
                let body: PracticeInput = req.decode()?;
                let view = self.mutate(|inner| {
                    let id = inner.state.add_practice(c.actor(), &body, wall())?;
                    inner.state.practice(c.viewer(), id)
                })?;
                reply.wire_status(req, 201, &view);
            }
            (_, _) if path.starts_with("/api/v1/practices/") => {
                let parts = req.rest("/api/v1/practices").unwrap_or_default();
                let id: u32 = parts
                    .first()
                    .and_then(|id| id.parse().ok())
                    .ok_or_else(|| not_found("practice"))?;
                match (req.method, &parts[1..]) {
                    ("GET", []) => {
                        let viewer = self.viewer(req);
                        let view = self.lock().state.practice(viewer, id)?;
                        reply.wire(req, &view);
                    }
                    ("PUT", []) => {
                        let c = self.caller(req)?;
                        let body: PracticeInput = req.decode()?;
                        let view = self.mutate(|inner| {
                            inner.state.replace_practice(c.actor(), id, &body)?;
                            inner.state.practice(c.viewer(), id)
                        })?;
                        reply.wire(req, &view);
                    }
                    ("DELETE", []) => {
                        let c = self.caller(req)?;
                        self.mutate(|inner| inner.state.delete_practice(c.actor(), id))?;
                        reply.wire(req, &Done { ok: true });
                    }
                    ("POST", ["done"]) => {
                        let c = self.caller(req)?;
                        let body: PracticeDone = if req.body_bytes()?.is_empty() {
                            PracticeDone::default()
                        } else {
                            req.decode()?
                        };
                        let today = self.mutate(|inner| {
                            inner
                                .state
                                .did_practice(c.actor(), id, &body.date, wall())?;
                            inner.state.today_view(c.viewer(), c.id, wall())
                        })?;
                        reply.wire_status(req, 201, &today);
                    }
                    _ => return Err(not_found("practice route")),
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
