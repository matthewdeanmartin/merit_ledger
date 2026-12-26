# Deploying to the board

**Board:** Waveshare ESP32-S3-Touch-LCD-1.47.
- MAC `28:84:85:b1:70:e4`
- 16 MiB flash, 8 MiB octal PSRAM
- One USB-C port, which enumerates as `303A:1001` (COM5)

Board notes, pins and the factory backup are in
`../microcontroller/boards/BOARD_SKILL_ESP32_S3_TOUCH_LCD_1_47.md`. Measured limits are in
[spec/measurements/s3-gate.md](spec/measurements/s3-gate.md).

**Status:** the board was repaved on 2026-10-18 (the Waveshare factory demo is gone; a backup exists).
It runs Merit Ledger at `http://meritledger.local/` and `https://meritledger.local/`.

## Settings

Wi-Fi is compiled into the firmware from the environment or a gitignored `.env`. `build.rs` looks
in this order:

1. `meritledger_rs/.env`
2. `./.env` (the repo root)
3. `$MINIFRAMEWORK_ENV`
4. `C:\github\.env`

```sh
MERITLEDGER_WIFI_SSID=...
MERITLEDGER_WIFI_PASSWORD=...
# optional
MERITLEDGER_HOSTNAME=meritledger
MERITLEDGER_SETUP_CODE=...      # first-run setup must quote it
```

The generic `MINIFRAMEWORK_WIFI_SSID`, `MINIFRAMEWORK_WIFI_PASSWORD`, `WIFI_SSID` and
`WIFI_PASSWORD` also work. The S3 radio is **2.4 GHz only**.

## Build

```sh
make certs                  # once: certs/meritledger.crt + .key from the household CA
make firmware               # TRANSPORT=http2 (default; includes HTTPS) | https | http
make firmware GATE=1        # adds the Sprint 1 load generators; never for daily use
```

The build writes the following to `meritledger_rs/.embuild/`:
- `meritledger-s3.bin`
- `bootloader.bin`
- `partition-table.bin`
- `deployment-images.json`, a manifest of sizes and SHA-256 that the deploy script checks

Compiling never opens a serial port.

## Flash

```sh
make board-check PORT=COM5  # read-only: identity, and would `update` be allowed?
make image-check            # is it the right image, and from which commits?
make update PORT=COM5       # the normal case: app only, keeps everyone's data; saves the old app first
make undo PORT=COM5         # put the old app back
make probe ADDRESS=<ip>     # strict check of the live board
make flash PORT=COM5        # FIRST INSTALL / REPAVE ONLY: erases the whole board
```

[The board guide](../microcontroller/miniframework/docs/BOARDS.md) explains the commands every app
shares. Each first checks the chip and the MAC.
`update` refuses unless the board already has Merit Ledger's partition table, so the `mlstate`
partition (people, sessions, and later the ledger) survives.

**After a `make flash`, press the board's RESET button.** After the first repave, the board
failed Wi-Fi authentication for minutes until it was reset by hand. App-only updates came back on
their own. The Wi-Fi signal where the board sat was weak (-84 dBm); if it drops off the network,
look at placement first.

## Rules

- The owner says yes before any flash, every session.
- `make flash` is for a first install or a deliberate repave only. Everything else is `make update`.
- Read board state over HTTP, not long serial captures:
  - `/api/v1/status`
  - `/api/v1/sys` (heap, Wi-Fi, TLS)
  - `/api/v1/log.txt` (recent log, including the PIN-hash timing at boot)
  - `/api/v1/admin/storage` (admin)
  - `/.well-known/ops/health` (public checks for mastomini-bots' `sre`: heap, Wi-Fi, clock,
    `store.people`, `store.slot`, and `sd.space` / `sd.journal` when a card is present)
- Windows curl needs `--ssl-no-revoke` for HTTPS checks against the household CA (it publishes no
  revocation list). It still verifies the chain and hostname; never use `-k`.

## After an update

- **Touch:** the boot log should say `touch: AXS5106L answers`. If taps land in the wrong place,
  touch a corner and open *Household → Messages → The board's screen*. "Last touch" shows the raw
  and the on-screen point; tick the mirror boxes until they agree. No reflash is needed.
- **Load:** `uv run tools/load_walk.py --url https://<board ip> --ca meritledger_rs/certs/household-ca.crt
  --person <id> --pin <PIN> --seconds 300`. Four phones log sits, and the walk deletes them
  afterwards. Watch `heap` (the internal free low point should stay above about 24 KiB) and any
  "REBOOTED" line.
- **Rate limits:** sign-up and setup, OAuth start, guest RSVPs, `frame.bmp` and export each have a
  token bucket (`METER` in `api.rs`). A refusal is 429 "busy" with `Retry-After`, or 503 when the
  whole board's budget is used up. PIN sign-in has its own lockout.
- **Before the clock is set** (the first minute after boot): reads work. Writes that stamp a time
  (entries, calls, events, RSVPs, reminders, backups) answer 503 `clock_not_set`, and the screen
  says it's setting the clock.

## Deployments

### December 20, 2026 · Shoji reader and internal RAM

The Waveshare S3 on COM12 matched `28:84:85:b1:70:e4`, 16 MiB flash and the installed layout. Both updates used the guarded app-only path. The final image was 3,034,784 bytes at 0x10000. SHA-256 was `bee6d59607dce59682fc43e0020f8ea0dadead05fb941bc2d76dfa930d29d150`. The board still reported setup complete, synchronized time and a nonblank AXS5106L ID. Physical touch interaction was not tested.

The original internal heap check failed at 10,487 bytes. A 1 KiB threshold left 25,143 bytes after loading the library. Preferring external RAM for general allocations left 95,359 bytes free after reading, with a largest block of 31,744 bytes and no failed allocations. The remaining warning was Wi-Fi signal at −80 to −83 dBm.

The Windows client followed the live catalogue and navigation links. The web entry point, four public precept sets, a reading and public practices all responded over verified HTTPS. No live writes to the ledger. The separate [reader handoff](sprints/shoji.md) describes the privacy test.

### 2026-10-19: Sprints 13–14 (touch menu, hardening)

- The owner attached the board and said to go ahead. COM5, MAC `28:84:85:b1:70:e4`, 16 MB, and
  `make board-check` confirmed the partition table.
- `make update`: app 2,979,792 bytes, written at `0x10000` only, hash verified. It came back on
  its own: build `4d813dc+`, clock synced.
- Boot log: `screen: JD9853 ready`, then `touch: AXS5106L answers (id 00 00 00)`. The chip ACKs
  at 0x63 with reset on pin 48, but its ID register reads zeros; a real touch confirms it.
- Health: 49 KiB internal free (lowest 38 KiB), largest block 31 KiB, 0 failed allocations,
  -85 dBm (warn, as before).
- Later, a series of touch fixes and A/B builds, all `make update` with the MAC checked. The
  last one is on the board: INT 48, reset 47, write-STOP-read; the chip ID is `510601`. Touch
  works, but every touch is a long press (open; see [docs/TOUCH.md](docs/TOUCH.md)).
- Wi-Fi dropped at minute 11 and then failed to authenticate (reason 2) on every build, even with
  touch disabled. The board is upstairs at the edge of range. miniframework now logs a scan while
  Wi-Fi is down.

### 2026-10-19: ops health endpoint (SRE sprint 0)

- Owner attached the board for this flash. COM5, MAC `28:84:85:b1:70:e4`, 16 MB. `make check`
  passed; `make board-check` confirmed the Merit Ledger partition table (its RTS reset restarted
  the board, which came back by itself).
- `make update`: app 2,381,152 / 6,291,456 bytes (37.8%), written at `0x10000` only, hash
  verified. No backup (owner's choice; slow USB).
- Before: build `9ee1a2e+`. After: build `970ff1d+`, setup done, clock synced; HTTP and strict
  HTTPS status 200 at `192.168.1.151`.
- Health all `ok`: 68 KiB internal free (lowest 65 KiB), largest block 31 KiB, −68 dBm, 1/16
  people, newest snapshot slot, SD card present (about 31 GB, almost empty), journal intact.
- Logs: `.local/ops-deploy-*.log`.
