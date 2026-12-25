//! Signing in with Mastodon and sharing to it.
use super::*;

impl App {
    pub(super) fn oauth(&self) -> Result<&Arc<miniframework::oauth::OAuth>, ApiError> {
        self.oauth.as_ref().ok_or_else(|| {
            ApiError::new(
                404,
                "no_oauth",
                "Mastodon sign-in isn't available on this build",
            )
        })
    }

    /// The text, account (person or 0 = bot) and visibility to publish
    /// `item` of `person` with, or None when it mustn't (or can't) go out.
    pub(super) fn publication(
        &self,
        state: &State,
        item: &crate::publish::Item,
        person: u32,
    ) -> Option<(u32, String, String)> {
        let outbox = self.outbox.as_ref()?;
        let p = state.person(person)?;
        let (account, instance) = match outbox.link_of(person) {
            Some(l) => (person, l.instance),
            None if outbox.bot_ready() => (0, outbox.view().bot_instance),
            None => return None,
        };
        // The board's address only works at home: link to it only on a
        // household instance.
        let local = instance
            .split_once("://")
            .map_or(instance.as_str(), |(_, h)| h)
            .split(['/', ':'])
            .next()
            .is_some_and(|h| h.ends_with(".local"));
        let link = local.then(|| match item {
            crate::publish::Item::Entry(..) => format!("{}/p/{person}", self.origin),
            crate::publish::Item::Post(post, ..) => format!("{}/v/{}", self.origin, post.vow),
        });
        let text = crate::publish::publishable(item, link.as_deref())?;
        let text = if account == 0 {
            // The bot says whose it is.
            format!("{}: {text}", p.display_name)
        } else {
            text
        };
        let visibility = crate::publish::check_visibility(&p.publish_visibility)
            .unwrap_or_else(|_| "unlisted".into());
        Some((account, text, visibility))
    }

    /// After a saved change: auto-publish new content, and make published
    /// items follow edits and deletes (best effort).
    pub(super) fn follow_publishing(
        &self,
        state: &State,
        before: &[StoredEntry],
        before_posts: &[StoredPost],
        before_vows: &[StoredVow],
    ) {
        let Some(outbox) = &self.outbox else { return };
        let now = wall().unwrap_or(0);
        let old: HashMap<u32, &StoredEntry> = before.iter().map(|e| (e.id, e)).collect();
        for e in &state.entries {
            let Some(kind) = state.kind(&e.kind) else {
                continue;
            };
            let item = crate::publish::Item::Entry(e, &kind);
            let key = crate::publish::key(&item);
            match old.get(&e.id) {
                None => {
                    let fresh = e.created + 3600 >= now;
                    let auto = state.person(e.person).is_some_and(|p| p.auto_publish);
                    if fresh && auto {
                        if let Some((account, text, vis)) = self.publication(state, &item, e.person)
                        {
                            outbox.publish(&key, account, text, &vis, now);
                        }
                    }
                }
                Some(o) if *o != e => match self.publication(state, &item, e.person) {
                    Some((_, text, _)) => outbox.edit(&key, text, now),
                    None => outbox.unpublish(&key, now),
                },
                _ => {}
            }
        }
        let now_ids: HashSet<u32> = state.entries.iter().map(|e| e.id).collect();
        for e in before.iter().filter(|e| !now_ids.contains(&e.id)) {
            outbox.unpublish(&format!("e{}", e.id), now);
        }
        let old_posts: HashMap<u32, &StoredPost> = before_posts.iter().map(|p| (p.id, p)).collect();
        let old_vows: HashMap<u32, &StoredVow> = before_vows.iter().map(|v| (v.id, v)).collect();
        for p in &state.posts {
            let Some(vow) = state.vows.iter().find(|v| v.id == p.vow) else {
                continue;
            };
            let vow_changed = old_vows
                .get(&vow.id)
                .is_some_and(|v| v.visibility != vow.visibility || v.text != vow.text);
            let body = Self::post_body(&self.sd, p);
            let item = crate::publish::Item::Post(p, vow, &body);
            let key = crate::publish::key(&item);
            match old_posts.get(&p.id) {
                None => {
                    let auto = state.person(p.person).is_some_and(|q| q.auto_publish);
                    if auto && p.created + 3600 >= now {
                        if let Some((account, text, vis)) = self.publication(state, &item, p.person)
                        {
                            outbox.publish(&key, account, text, &vis, now);
                        }
                    }
                }
                Some(o) if *o != p || vow_changed => match self.publication(state, &item, p.person)
                {
                    Some((_, text, _)) => outbox.edit(&key, text, now),
                    None => outbox.unpublish(&key, now),
                },
                _ => {}
            }
        }
        let post_ids: HashSet<u32> = state.posts.iter().map(|p| p.id).collect();
        for p in before_posts.iter().filter(|p| !post_ids.contains(&p.id)) {
            outbox.unpublish(&format!("p{}", p.id), now);
        }
    }

    /// The share button: publish one item now.
    pub(super) fn share(
        &self,
        c: Caller,
        item_kind: char,
        id: u32,
    ) -> Result<PublishResult, ApiError> {
        let outbox = self.outbox()?;
        let inner = self.lock();
        let state = &inner.state;
        let not_found = || ApiError::not_found("No such item");
        let refuse = || {
            ApiError::new(
                409,
                "not_publishable",
                "Only your public practice and posts on public vows go to Mastodon (and not demerits or repentance)",
            )
        };
        let (person, publication, key) = match item_kind {
            'e' => {
                let e = state
                    .entries
                    .iter()
                    .find(|e| e.id == id)
                    .ok_or_else(not_found)?;
                let kind = state.kind(&e.kind).ok_or_else(not_found)?;
                let item = crate::publish::Item::Entry(e, &kind);
                (
                    e.person,
                    self.publication(state, &item, e.person),
                    crate::publish::key(&item),
                )
            }
            _ => {
                let p = state
                    .posts
                    .iter()
                    .find(|p| p.id == id)
                    .ok_or_else(not_found)?;
                let vow = state
                    .vows
                    .iter()
                    .find(|v| v.id == p.vow)
                    .ok_or_else(not_found)?;
                let body = Self::post_body(&self.sd, p);
                let item = crate::publish::Item::Post(p, vow, &body);
                (
                    p.person,
                    self.publication(state, &item, p.person),
                    crate::publish::key(&item),
                )
            }
        };
        if person != c.id {
            return Err(ApiError::new(
                403,
                "forbidden",
                "You can share only your own",
            ));
        }
        if !outbox.bot_ready() && outbox.link_of(person).is_none() {
            return Err(ApiError::new(
                409,
                "no_account",
                "Link your Mastodon account in Settings first (or ask an admin to set up the household bot)",
            ));
        }
        let (account, text, visibility) = publication.ok_or_else(refuse)?;
        let as_whom = if account == 0 {
            outbox.view().bot_handle
        } else {
            outbox
                .link_of(account)
                .map(|l| l.handle)
                .unwrap_or_default()
        };
        drop(inner);
        let queued = outbox.publish(&key, account, text, &visibility, wall().unwrap_or(0));
        Ok(PublishResult {
            state: if queued { "queued" } else { "already" }.into(),
            as_whom,
        })
    }

    /// Where a Mastodon sign-in or link stands; when the framework hands
    /// over the identity, it becomes a session or a link here.
    pub(super) fn oauth_status(
        &self,
        req: &Request<'_>,
        reply: &mut Reply<'_>,
        ticket: &str,
    ) -> Result<OAuthStatus, ApiError> {
        use miniframework::oauth::Poll;
        let status = |state: &str| OAuthStatus {
            state: state.into(),
            ..Default::default()
        };
        let oauth = self.oauth()?;
        Ok(match oauth.poll(req, ticket) {
            Poll::Waiting => status("waiting"),
            Poll::Redirect(location) => OAuthStatus {
                location,
                ..status("redirect")
            },
            Poll::Failed(message) => OAuthStatus {
                message,
                ..status("failed")
            },
            Poll::Done(identity, intent) => {
                let token = oauth.take_token(&identity);
                let outcome = if let Some(person) = intent.strip_prefix("link:") {
                    let person: u32 = person.parse().unwrap_or(0);
                    let base = self
                        .instances
                        .iter()
                        .find(|p| p.id == identity.provider)
                        .map(|p| (p.base.clone(), p.trust))
                        .map(Ok)
                        .unwrap_or_else(|| {
                            public_provider(&identity.provider).map(|p| (p.base, p.trust))
                        });
                    base.and_then(|(base, trust)| {
                        self.mutate(|inner| {
                            inner.state.link_identity(
                                person,
                                &identity.provider,
                                &identity.subject,
                                &identity.handle,
                            )
                        })?;
                        if let (Some(token), Some(outbox)) = (token, &self.outbox) {
                            outbox.save_link(
                                person,
                                &crate::outbound::StoredLink {
                                    provider: identity.provider.clone(),
                                    instance: base,
                                    subject: identity.subject.clone(),
                                    handle: identity.handle.clone(),
                                    token,
                                    anchor: if trust == miniframework::oauth::Trust::Household {
                                        "household-ca".into()
                                    } else {
                                        "public".into()
                                    },
                                },
                            )?;
                        }
                        Ok("linked")
                    })
                } else {
                    self.mutate(|inner| {
                        let id = inner
                            .state
                            .person_for_identity(&identity.provider, &identity.subject)?;
                        Self::sign_in(inner, id, req, reply)
                    })
                    .map(|_| "signed_in")
                };
                match outcome {
                    Ok(result) => {
                        log::info!("Mastodon {result}: {}", identity.handle);
                        OAuthStatus {
                            result: result.into(),
                            ..status("done")
                        }
                    }
                    Err(e) => OAuthStatus {
                        message: e.message,
                        ..status("failed")
                    },
                }
            }
        })
    }

    /// Mastodon sign-in, linking, and sharing (Sprint 11).
    pub(super) fn route_mastodon(
        &self,
        req: &Request<'_>,
        reply: &mut Reply<'_>,
    ) -> Result<bool, ApiError> {
        let path = req.path;
        match (req.method, path) {
            ("GET", "/api/v1/auth/providers") => {
                let providers = if self.oauth.is_some() {
                    self.instances
                        .iter()
                        .map(|p| ProviderView {
                            id: p.id.clone(),
                            name: p.id.clone(),
                            base: p.base.clone(),
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                reply.wire(req, &ProviderList { providers });
            }
            ("POST", "/api/v1/auth/oauth/start") => {
                let start: OAuthStart = req.decode()?;
                let oauth = self.oauth()?;
                let host = req.header("Host").trim();
                let origin = format!("{}://{host}", if req.secure { "https" } else { "http" });
                let provider = self
                    .instances
                    .iter()
                    .find(|p| p.id == start.provider)
                    .cloned()
                    .map(Ok)
                    .unwrap_or_else(|| public_provider(&start.provider))?;
                let intent = if start.link {
                    format!("link:{}", self.caller(req)?.id)
                } else {
                    "login".into()
                };
                let ticket = oauth.start_provider(provider, &origin, intent, start.link)?;
                reply.header("Set-Cookie", oauth.cookie(&ticket, req.secure));
                reply.wire(req, &OAuthTicket { ticket });
            }
            ("GET", _) if path.starts_with("/api/v1/auth/oauth/") => {
                let ticket = &path["/api/v1/auth/oauth/".len()..];
                let status = self.oauth_status(req, reply, ticket)?;
                reply.wire(req, &status);
            }
            ("DELETE", "/api/v1/me/mastodon") => {
                let c = self.caller(req)?;
                let me = self.mutate(|inner| {
                    inner.state.unlink(c.id)?;
                    Self::me(&inner.state, c.id)
                })?;
                if let Some(outbox) = &self.outbox {
                    outbox.remove_link(c.id, wall().unwrap_or(0));
                }
                reply.wire(req, &me);
            }
            ("POST", _) if path.starts_with("/api/v1/entries/") && path.ends_with("/publish") => {
                let c = self.caller(req)?;
                let id: u32 = match req.rest("/api/v1/entries").as_deref() {
                    Some([id, "publish"]) => id.parse().ok(),
                    _ => None,
                }
                .ok_or_else(|| ApiError::not_found("No such entry"))?;
                let result = self.share(c, 'e', id)?;
                reply.wire_status(req, 202, &result);
            }
            ("POST", _) if path.starts_with("/api/v1/posts/") && path.ends_with("/publish") => {
                let c = self.caller(req)?;
                let id: u32 = match req.rest("/api/v1/posts").as_deref() {
                    Some([id, "publish"]) => id.parse().ok(),
                    _ => None,
                }
                .ok_or_else(|| ApiError::not_found("No such post"))?;
                let result = self.share(c, 'p', id)?;
                reply.wire_status(req, 202, &result);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
