//! The household library and its readers.
use super::*;

impl App {
    /// Reading lists (Sprint 12). The phone searches Open Library itself;
    /// these store what people save, and log reading sessions.
    pub(super) fn route_reading(
        &self,
        req: &Request<'_>,
        reply: &mut Reply<'_>,
    ) -> Result<bool, ApiError> {
        let path = req.path;
        match (req.method, path) {
            ("GET", "/api/v1/shelf") => {
                let viewer = self.viewer(req);
                let books = self.lock().state.shelf(viewer);
                reply.wire(req, &ReadingList { books });
            }
            ("GET", "/api/v1/reading") => {
                let c = self.caller(req)?;
                let person = req
                    .param_num::<u32>("person")?
                    .filter(|p| *p != 0)
                    .unwrap_or(c.id);
                let books = self.lock().state.readings_of(c.viewer(), person);
                reply.wire(req, &ReadingList { books });
            }
            ("POST", "/api/v1/reading") => {
                let c = self.caller(req)?;
                let body: ReadingInput = req.decode()?;
                let books = self.mutate(|inner| {
                    inner.state.add_reading(c.actor(), &body, wall())?;
                    Ok(inner.state.readings_of(c.viewer(), c.id))
                })?;
                reply.wire_status(req, 201, &ReadingList { books });
            }
            (_, _) if path.starts_with("/api/v1/reading/") => {
                let c = self.caller(req)?;
                let parts = req.rest("/api/v1/reading").unwrap_or_default();
                let id: u32 = parts
                    .first()
                    .and_then(|id| id.parse().ok())
                    .ok_or_else(|| ApiError::not_found("No such book on a list"))?;
                let person = self
                    .lock()
                    .state
                    .readings
                    .iter()
                    .find(|r| r.id == id)
                    .map_or(c.id, |r| r.person);
                let books = match (req.method, &parts[1..]) {
                    ("PATCH", []) => {
                        let body: ReadingUpdate = req.decode()?;
                        self.mutate(|inner| {
                            inner.state.update_reading(c.actor(), id, &body, wall())?;
                            Ok(inner.state.readings_of(c.viewer(), person))
                        })?
                    }
                    ("DELETE", []) => self.mutate(|inner| {
                        inner.state.delete_reading(c.actor(), id)?;
                        Ok(inner.state.readings_of(c.viewer(), person))
                    })?,
                    ("POST", ["log"]) => {
                        let body: ReadingLog = req.decode()?;
                        self.mutate(|inner| {
                            inner.state.log_reading(c.actor(), id, &body, wall())?;
                            Ok(inner.state.readings_of(c.viewer(), person))
                        })?
                    }
                    _ => return Err(ApiError::not_found("No such reading route")),
                };
                reply.wire(req, &ReadingList { books });
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
