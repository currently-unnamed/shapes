//! The date of the release, for the About dialog: `SHAPES_RELEASED`, as `2026-12-15`.
//!
//! The day of the commit that is built — a release is built from its own commit, so
//! that is the day it was cut — asked of git. Where there is no git to ask (a source
//! archive), `SOURCE_DATE_EPOCH` if the packager set it, and failing that the day of the
//! build. Nothing is added to the tree for it: no crate, and no date to keep by hand.

use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// A count of days since 1970-01-01 as a date. Howard Hinnant's `civil_from_days`.
fn date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}

fn main() {
    let committed = Command::new("git").args(["log", "-1", "--format=%cs"]).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| s.len() == 10);
    let epoch = std::env::var("SOURCE_DATE_EPOCH").ok().and_then(|s| s.parse::<i64>().ok());
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let released = committed.unwrap_or_else(|| date(epoch.unwrap_or(now).div_euclid(86_400)));
    println!("cargo:rustc-env=SHAPES_RELEASED={released}");
    // The tap the formula is published to, for the update check (`update.rs`): read from
    // `dist`'s own file, so that the app and the release agree without it written twice.
    let dist = std::fs::read_to_string(std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default()).join("dist-workspace.toml")).unwrap_or_default();
    if let Some(tap) = dist.lines().find_map(|l| l.trim().strip_prefix("tap = ")).map(|t| t.trim().trim_matches('"')).filter(|t| !t.is_empty()) {
        println!("cargo:rustc-env=SHAPES_TAP={tap}");
    }
    println!("cargo:rerun-if-changed=dist-workspace.toml");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
}
