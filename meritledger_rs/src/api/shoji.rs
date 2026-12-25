//! The Shoji reader screens.
use super::*;

impl App {
    // Use the public practice projection even on a browser with a member
    // cookie. Household entries, personal vows and notes stay in the site.
    pub(super) fn shoji(&self, req: &Request<'_>) -> Result<shoji_ui::Screen, ApiError> {
        const PAGE: usize = 10;
        let mut screen = shoji_ui::Screen::new(
            "Merit Ledger",
            &[
                ("Precepts", "?page=precepts"),
                ("Practices", "?page=practices"),
            ],
        );
        let offset = req.param_num::<usize>("offset")?.unwrap_or(0);
        if req.param("page").as_deref() == Some("practices") {
            let practices = self.lock().state.practices_for(Viewer::anonymous());
            if let Some(id) = req.param_num::<u32>("id")? {
                if let Some(p) = practices.iter().find(|p| p.id == id) {
                    screen.text("Practice", &p.title);
                    for (idx, step) in p.elements.iter().enumerate() {
                        let name = if step.title.is_empty() {
                            &step.kind
                        } else {
                            &step.title
                        };
                        let mut detail = step.note.clone();
                        if step.minutes > 0 {
                            detail.push_str(&format!(" · {} min", step.minutes));
                        }
                        if step.count > 0 {
                            detail.push_str(&format!(" · {} repetitions", step.count));
                        }
                        if detail.is_empty() {
                            detail = step.kind.clone();
                        }
                        screen.text(&format!("{} · {name}", idx + 1), detail);
                    }
                } else {
                    screen.text("Practice", "Unavailable");
                }
            } else {
                if practices.is_empty() {
                    screen.text("Practices", "No public practices have been shared.");
                }
                if offset > 0 {
                    screen.go(
                        "Previous",
                        &format!("?page=practices&offset={}", offset.saturating_sub(PAGE)),
                    );
                }
                for p in practices.iter().skip(offset).take(PAGE) {
                    screen.row(
                        &p.title,
                        format!("{} steps", p.elements.len()),
                        0,
                        &format!("?page=practices&id={}", p.id),
                    );
                }
                if offset.saturating_add(PAGE) < practices.len() {
                    screen.go("Next", &format!("?page=practices&offset={}", offset + PAGE));
                }
            }
        } else if let Some(index) = req.param_num::<usize>("set")? {
            let set = crate::precepts::sets()
                .get(index)
                .ok_or_else(|| ApiError::bad_request("Unknown collection"))?;
            screen.text("Collection", &set.title);
            screen.text("Review status", &set.provenance);
            if let Some(i) = req.param_num::<usize>("item")? {
                let item = set
                    .items
                    .get(i)
                    .ok_or_else(|| ApiError::bad_request("Unknown precept"))?;
                screen.text(&item.title, &item.text);
                screen.text(&item.label_zh, &item.quote);
                screen.text("Source", &set.source.canon);
                screen.text("References", item.cite.join(", "));
                if i + 1 < set.items.len() {
                    screen.go("Next precept", &format!("?set={index}&item={}", i + 1));
                }
            } else {
                if offset > 0 {
                    screen.go(
                        "Previous",
                        &format!("?set={index}&offset={}", offset.saturating_sub(PAGE)),
                    );
                }
                for (i, item) in set.items.iter().enumerate().skip(offset).take(PAGE) {
                    screen.row(
                        &item.title,
                        format!("{} {}", item.kind, item.n),
                        0,
                        &format!("?set={index}&item={i}"),
                    );
                }
                if offset.saturating_add(PAGE) < set.items.len() {
                    screen.go("Next", &format!("?set={index}&offset={}", offset + PAGE));
                }
            }
        } else {
            for (index, set) in crate::precepts::sets().iter().enumerate() {
                screen.row(
                    &set.title,
                    format!("{} precepts", set.items.len()),
                    0,
                    &format!("?set={index}"),
                );
            }
        }
        Ok(screen)
    }
}
