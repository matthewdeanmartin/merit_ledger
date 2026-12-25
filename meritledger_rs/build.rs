//! Firmware settings come from the environment or a gitignored `.env`; see
//! `miniframework_build::Settings`. Values are never printed.
use miniframework_build::{bundled_web, certificate, firmware, fonts, Settings};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // Glyph atlases for the board's screen, and the desktop's preview of it.
    // Pali and Sanskrit names need their diacritics.
    let text = format!("{}āīūēōĀĪŪṃṇḷṭḍṅś", fonts::TEXT);
    fonts::generate(&fonts::hyperlegible(&text));

    certificate("MERITLEDGER", "meritledger");
    bundled_web();

    // Settings are compiled into firmware only; the desktop server reads its
    // own at run time.
    if !firmware() {
        return;
    }
    #[cfg(feature = "esp32")]
    embuild::espidf::sysenv::output();
    let mut settings = Settings::load("../../.env");
    settings.board("MERITLEDGER");
    // A Brevo *API* key (xkeysib-...), not an SMTP key.
    settings.compile_in(
        "MERITLEDGER_BREVO_API_KEY",
        &["BREVO_API_KEY", "BREVO_OTHER_KEY"],
    );
    settings.compile_in("MERITLEDGER_MAIL_FROM", &["BREVO_SENDER"]);
}
