//! Vows and their terms.
use super::*;

impl App {
    pub(super) fn vow_detail(
        &self,
        state: &State,
        viewer: Viewer,
        id: u32,
    ) -> Result<VowDetail, ApiError> {
        state.vow_detail(viewer, id, &|p| Self::post_body(&self.sd, p))
    }

    pub(super) fn vows_page(
        &self,
        state: &State,
        viewer: Viewer,
        person: u32,
    ) -> Result<VowsPage, ApiError> {
        state.vows_page(viewer, person, 30, &|p| Self::post_body(&self.sd, p))
    }

    /// Vows, their posts and precepts (Sprint 9). Reading is public, like
    /// profiles; changing is for the vow's person (or an admin).
    pub(super) fn route_vows(
        &self,
        req: &Request<'_>,
        reply: &mut Reply<'_>,
    ) -> Result<bool, ApiError> {
        let path = req.path;
        let not_found = |what: &str| ApiError::not_found(format!("No such {what}"));
        match (req.method, path) {
            ("GET", "/api/v1/precepts") => {
                reply.wire(
                    req,
                    &PreceptCatalog {
                        sets: crate::precepts::sets().to_vec(),
                    },
                );
            }
            ("GET", _) if path.starts_with("/api/v1/people/") && path.ends_with("/vows") => {
                let viewer = self.viewer(req);
                let person: u32 = match req.rest("/api/v1/people").as_deref() {
                    Some([id, "vows"]) => id.parse().ok(),
                    _ => None,
                }
                .ok_or_else(|| not_found("person"))?;
                let page = self.vows_page(&self.lock().state, viewer, person)?;
                reply.wire(req, &page);
            }
            ("PUT" | "DELETE", _) if path.starts_with("/api/v1/me/precepts/") => {
                let c = self.caller(req)?;
                let set = Self::id_after(req, "/api/v1/me/precepts")
                    .ok_or_else(|| not_found("precept set"))?;
                let page = if req.method == "PUT" {
                    let body: PreceptsInput = req.decode()?;
                    self.mutate(|inner| {
                        inner.state.set_precepts(c.actor(), &set, &body, wall())?;
                        self.vows_page(&inner.state, c.viewer(), c.id)
                    })?
                } else {
                    self.mutate(|inner| {
                        inner.state.remove_precepts(c.actor(), &set)?;
                        self.vows_page(&inner.state, c.viewer(), c.id)
                    })?
                };
                reply.wire(req, &page);
            }
            ("GET", "/api/v1/vows") => {
                let c = self.caller(req)?;
                let page = self.vows_page(&self.lock().state, c.viewer(), c.id)?;
                reply.wire(req, &page);
            }
            ("POST", "/api/v1/vows") => {
                let c = self.caller(req)?;
                let body: VowInput = req.decode()?;
                let detail = self.mutate(|inner| {
                    let id = inner.state.add_vow(c.actor(), &body, wall())?;
                    self.vow_detail(&inner.state, c.viewer(), id)
                })?;
                reply.wire_status(req, 201, &detail);
            }
            (_, _) if path.starts_with("/api/v1/vows/") => {
                let parts = req.rest("/api/v1/vows").unwrap_or_default();
                let id: u32 = parts
                    .first()
                    .and_then(|id| id.parse().ok())
                    .ok_or_else(|| not_found("vow"))?;
                match (req.method, &parts[1..]) {
                    ("GET", []) => {
                        let viewer = self.viewer(req);
                        let detail = self.vow_detail(&self.lock().state, viewer, id)?;
                        reply.wire(req, &detail);
                    }
                    ("PATCH", []) => {
                        let c = self.caller(req)?;
                        let body: VowUpdate = req.decode()?;
                        let detail = self.mutate(|inner| {
                            inner.state.update_vow(c.actor(), id, &body)?;
                            self.vow_detail(&inner.state, c.viewer(), id)
                        })?;
                        reply.wire(req, &detail);
                    }
                    ("DELETE", []) => {
                        let c = self.caller(req)?;
                        let gone = self.mutate(|inner| inner.state.delete_vow(c.actor(), id))?;
                        self.remove_bodies(POSTS_DIR, &gone);
                        reply.wire(req, &Done { ok: true });
                    }
                    ("POST", ["posts"]) => {
                        let c = self.caller(req)?;
                        let body: PostInput = req.decode()?;
                        let card = self.sd.present();
                        let detail = self.mutate(|inner| {
                            let (_, write) =
                                inner.state.add_post(c.actor(), id, &body, card, wall())?;
                            self.write_body(POSTS_DIR, write)?;
                            self.vow_detail(&inner.state, c.viewer(), id)
                        })?;
                        reply.wire_status(req, 201, &detail);
                    }
                    ("POST", [action]) => {
                        let c = self.caller(req)?;
                        let action =
                            vows::Action::parse(action).ok_or_else(|| not_found("action"))?;
                        let body: VowActionInput = if req.body_bytes()?.is_empty() {
                            VowActionInput::default()
                        } else {
                            req.decode()?
                        };
                        let detail = self.mutate(|inner| {
                            inner
                                .state
                                .vow_action(c.actor(), id, action, &body, wall())?;
                            self.vow_detail(&inner.state, c.viewer(), id)
                        })?;
                        reply.wire(req, &detail);
                    }
                    _ => return Err(not_found("vow route")),
                }
            }
            (_, _) if path.starts_with("/api/v1/posts/") => {
                let id: u32 = Self::id_after(req, "/api/v1/posts")
                    .and_then(|id| id.parse().ok())
                    .ok_or_else(|| not_found("post"))?;
                match req.method {
                    "GET" => {
                        let viewer = self.viewer(req);
                        let inner = self.lock();
                        let view = inner
                            .state
                            .posts
                            .iter()
                            .find(|p| p.id == id)
                            .and_then(|p| {
                                inner
                                    .state
                                    .post_view(viewer, p, &|p| Self::post_body(&self.sd, p))
                            })
                            .ok_or_else(|| not_found("post"))?;
                        reply.wire(req, &view);
                    }
                    "PUT" => {
                        let c = self.caller(req)?;
                        let body: PostInput = req.decode()?;
                        let card = self.sd.present();
                        let detail = self.mutate(|inner| {
                            let write =
                                inner
                                    .state
                                    .update_post(c.actor(), id, &body, card, wall())?;
                            self.write_body(POSTS_DIR, write)?;
                            let vow = inner
                                .state
                                .posts
                                .iter()
                                .find(|p| p.id == id)
                                .map_or(0, |p| p.vow);
                            self.vow_detail(&inner.state, c.viewer(), vow)
                        })?;
                        reply.wire(req, &detail);
                    }
                    "DELETE" => {
                        let c = self.caller(req)?;
                        let (on_card, detail) = self.mutate(|inner| {
                            let vow = inner
                                .state
                                .posts
                                .iter()
                                .find(|p| p.id == id)
                                .map_or(0, |p| p.vow);
                            let on_card = inner.state.delete_post(c.actor(), id)?;
                            Ok((on_card, self.vow_detail(&inner.state, c.viewer(), vow)?))
                        })?;
                        if on_card {
                            self.remove_bodies(POSTS_DIR, &[id]);
                        }
                        reply.wire(req, &detail);
                    }
                    _ => return Err(not_found("post route")),
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
