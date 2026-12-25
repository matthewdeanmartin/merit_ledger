//! Export, import, backups and restores.
use super::*;

impl App {
    /// Export, import, CSV and backups (Sprint 5), or `Ok(false)`.
    pub(super) fn route_transfer(
        &self,
        req: &Request<'_>,
        reply: &mut Reply<'_>,
    ) -> Result<bool, ApiError> {
        let path = req.path;
        let read_failed = |e: std::io::Error| {
            log::error!("reading the journal: {e}");
            ApiError::new(500, "storage_failed", "Could not read the SD card")
        };
        match (req.method, path) {
            ("GET", "/api/v1/admin/export.json") => {
                self.admin(req)?;
                let now = wall().unwrap_or(0);
                let (bytes, name) = {
                    let inner = self.lock();
                    let (post, text) = self.bodies();
                    let bodies = transfer::Bodies {
                        post: &post,
                        text: &text,
                    };
                    let doc = transfer::export(&inner.state, inner.journal.as_ref(), now, &bodies)
                        .map_err(read_failed)?;
                    let day = inner
                        .state
                        .today(wall())
                        .map_or_else(|| "export".to_string(), |d| d.iso());
                    (
                        wire::to_vec(Format::Json, &doc).map_err(ApiError::from)?,
                        day,
                    )
                };
                reply.owned(200, "application/json", bytes);
                reply.header(
                    "Content-Disposition",
                    format!("attachment; filename=\"meritledger-{name}.json\""),
                );
            }
            ("GET", _) if path.starts_with("/api/v1/people/") && path.ends_with("/entries.csv") => {
                let c = self.caller(req)?;
                let person: u32 = match req.rest("/api/v1/people").as_deref() {
                    Some([id, "entries.csv"]) => id.parse().ok(),
                    _ => None,
                }
                .ok_or_else(|| ApiError::not_found("No such person"))?;
                if person != c.id && !c.admin {
                    return Err(ApiError::new(
                        403,
                        "forbidden",
                        "You can download your own entries",
                    ));
                }
                let (csv, name) = {
                    let inner = self.lock();
                    let entries =
                        transfer::entries_of(&inner.state, inner.journal.as_ref(), person, None)
                            .map_err(read_failed)?;
                    let name = inner
                        .state
                        .person(person)
                        .map_or_else(|| "entries".to_string(), |p| p.display_name.clone());
                    (
                        transfer::csv(&inner.state, &entries, c.viewer(), person),
                        name,
                    )
                };
                reply.owned(200, "text/csv; charset=utf-8", csv.into_bytes());
                let safe: String = name
                    .chars()
                    .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
                    .collect();
                reply.header(
                    "Content-Disposition",
                    format!("attachment; filename=\"meritledger-{safe}.csv\""),
                );
            }
            ("POST", "/api/v1/admin/import") => {
                self.admin(req)?;
                let dry_run = req.param("dry_run").is_some_and(|v| v != "0");
                let mut body = Vec::new();
                req.body_reader()
                    .read_to_end(&mut body)
                    .map_err(|e| ApiError::bad_request(format!("Reading the upload: {e}")))?;
                let doc: ExportDoc = wire::decode(Format::Json, &body).map_err(|e| {
                    ApiError::bad_request(format!("Not a Merit Ledger export: {e}"))
                })?;
                let existing: HashSet<transfer::Fingerprint> = {
                    let inner = self.lock();
                    transfer::all_entries(&inner.state, inner.journal.as_ref())
                        .map_err(read_failed)?
                        .iter()
                        .map(transfer::fingerprint)
                        .collect()
                };
                let report = if dry_run {
                    let mut inner = self.lock();
                    inner
                        .state
                        .import(&doc, &existing, false, wall())
                        .map_err(ApiError::bad_request)?
                        .0
                } else {
                    self.mutate(|inner| {
                        let (report, older) = inner
                            .state
                            .import(&doc, &existing, true, wall())
                            .map_err(ApiError::bad_request)?;
                        inner.pending.extend(older);
                        self.spill_bodies(&mut inner.state)?;
                        Ok(report)
                    })?
                };
                reply.wire(req, &report);
            }
            ("POST", "/api/v1/admin/backups") => {
                self.admin(req)?;
                if !self.sd.present() {
                    return Err(ApiError::new(409, "no_card", "Backups need an SD card"));
                }
                let now = wall().ok_or_else(|| {
                    ApiError::new(
                        503,
                        "clock_not_set",
                        "The board's clock isn't set yet; try again in a minute",
                    )
                })?;
                self.backup_now(now).map_err(|e| {
                    ApiError::new(500, "storage_failed", format!("Backup failed: {e}"))
                })?;
                let names = self
                    .sd
                    .list(BACKUP_DIR)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|n| n.ends_with(".json"))
                    .rev()
                    .collect();
                reply.wire_status(req, 201, &BackupList { names });
            }
            ("GET", "/api/v1/admin/backups") => {
                self.admin(req)?;
                let names = self
                    .sd
                    .list(BACKUP_DIR)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|n| n.ends_with(".json"))
                    .rev()
                    .collect();
                reply.wire(req, &BackupList { names });
            }
            ("GET", _) if path.starts_with("/api/v1/admin/backups/") => {
                self.admin(req)?;
                let name = Self::id_after(req, "/api/v1/admin/backups")
                    .filter(|n| {
                        n.len() == 15 && n.ends_with(".json") && Date::parse(&n[..10]).is_some()
                    })
                    .ok_or_else(|| ApiError::not_found("No such backup"))?;
                let file = self
                    .sd
                    .path(&format!("{BACKUP_DIR}/{name}"))
                    .and_then(std::fs::File::open)
                    .map_err(|_| ApiError::not_found("No such backup"))?;
                let len = file.metadata().map_err(read_failed)?.len();
                reply.stream(200, "application/json", len, Box::new(file));
                reply.header(
                    "Content-Disposition",
                    format!("attachment; filename=\"meritledger-{name}\""),
                );
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
