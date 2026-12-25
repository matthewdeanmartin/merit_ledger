# Household Shoji reader · December 20, 2026

Completed alongside the household framework upgrades. The board publishes `rel=shoji` at `/api/v1/shoji`. The reader uses the public practice projection, including when the browser has a member cookie. It lists practice steps, precept sets, readings, review status and source references. It has no write controls. The Angular app and board touch interface remain responsible for recording activity.

The shared wire model lives in `../microcontroller/thumbos/shoji-ui` relative to the repository root. The board selects all content. No stored entity changed. Tests in `meritledger_rs/tests/api.rs` cover the screen contract and invalid set indices. The practice tests check that private sequences cannot be listed or opened anonymously or through an owner or admin cookie.

The desktop gate passed and the [deployment record](../DEPLOY.md) covers hardware checks. Wi-Fi was weak during the trial. A physical tap test and the existing long-term restore checks remain separate from this reader.
