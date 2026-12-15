//! DepotDownloader, the second download tool in the psp image: the one
//! that can log in with a **Steam QR code** (SteamCMD cannot) and that
//! remembers a login as Steam's own refresh token rather than a password.
//!
//! The panel uses it for every logged-in path except a saved password
//! account: QR sign-in, one-time password sign-in (Steam Guard codes are
//! typed into its stdin from the browser), and the remembered sign-in.
//!
//! Its console output is the interface, so this module parses it: the QR
//! code (printed as `██` text art, two characters per module, refreshed
//! about every 30 s), the Steam Guard prompts (printed WITHOUT a trailing
//! newline), the account a QR scan logged into, and the depot manifests it
//! installed. DepotDownloader writes no Steam `appmanifest_*.acf`, which
//! is where the panel reads the installed build from, so [`patch_acf`]
//! records the result there.
//!
//! All strings were read from DepotDownloader 3.4.0 (the version psp pins).

use serde::Serialize;

use super::version::APP_ID;

/// Runs as `steam` (see `steam_update::ROOT_SCRIPT`). `OMNIPAL_DD_MODE`:
/// `update` downloads into `/palworld`; `signin` only fetches the manifests
/// (proves the login can get the current build, writes no game files).
/// `OMNIPAL_DD_LOGIN`: `qr` | `password` | `session`. With
/// `OMNIPAL_REMEMBER=1` (always for `session`), DepotDownloader's state
/// lives in the panel's sign-in store; otherwise in a temp dir deleted on
/// exit, so a one-time login leaves nothing behind.
const DD_SCRIPT: &str = r#"set -u
exec 2>&1
APP=__APP__
SESSION=/home/steam/omnipal-session
say() { echo "[omnipal-update] $*"; }
mode="${OMNIPAL_DD_MODE:-update}"
login="${OMNIPAL_DD_LOGIN:-qr}"
remember=()
if [ "${OMNIPAL_REMEMBER:-0}" = 1 ] || [ "$login" = session ]; then
  base="$SESSION/home"
  remember=(-remember-password)
else
  base=$(mktemp -d)
  trap 'rm -rf "$base"' EXIT
fi
mkdir -p "$base/.local/share"
# .NET keeps DepotDownloader's account.config (the login token) under the
# local application data folder: point both HOME and XDG_DATA_HOME at base.
export HOME="$base" XDG_DATA_HOME="$base/.local/share"
cd "$base" || exit 1
case "$login" in
  qr) auth=(-qr) ;;
  password) auth=(-username "$STEAM_USERNAME" -password "$STEAM_PASSWORD") ;;
  session) auth=(-username "$STEAM_USERNAME") ;;
  *) say "unknown login ${login}"; exit 2 ;;
esac
if [ "$mode" = signin ]; then
  target=(-manifest-only -dir "$(mktemp -d)")
  say "Signing in to Steam (${login}) and checking that app ${APP} can be downloaded"
else
  mkdir -p /palworld/steamapps
  target=(-dir /palworld -validate)
  say "Downloading app ${APP} with DepotDownloader (${login} login)"
fi
DepotDownloader -app "$APP" -os windows -osarch 64 -loginid "${OMNIPAL_LOGINID:-0}" \
  "${auth[@]}" "${remember[@]}" "${target[@]}"
rc=$?
if [ "$rc" -eq 0 ]; then say "RESULT ok"; exit 0; fi
say "DepotDownloader exit code ${rc}"
say "RESULT failed"
exit 10
"#;

/// The DepotDownloader job script (as `steam`), passed in the environment.
pub fn dd_script() -> String {
    DD_SCRIPT.replace("__APP__", &APP_ID.to_string())
}

/// Lines that prove a DepotDownloader run failed even when it exits 0.
pub fn output_failed(lines: &[String]) -> bool {
    lines.iter().any(|l| {
        l.contains("was not completely downloaded")
            || l.contains("Unable to download manifest")
            || l.contains("Failed to authenticate with Steam")
            || l.contains("Encountered 401")
    })
}

/// What a job is waiting for from a person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Prompt {
    /// `qr`: scan `qr` with the Steam app · `code`: type a Steam Guard code
    /// · `confirm`: approve the sign-in in the Steam app · `password`:
    /// Steam wants the password again (a remembered sign-in expired).
    pub kind: String,
    /// One line for the UI.
    pub message: String,
    /// For `code`: `authenticator` | `email`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_kind: Option<String>,
    /// For `qr`: the module matrix, one string of `0`/`1` per row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qr: Option<Vec<String>>,
}

/// A Steam Guard (or password) prompt in a line or an unterminated chunk.
pub fn detect_prompt(text: &str) -> Option<Prompt> {
    let t = text.trim();
    let prompt = |kind: &str, message: &str, code_kind: Option<&str>| Prompt {
        kind: kind.into(),
        message: message.into(),
        code_kind: code_kind.map(str::to_owned),
        qr: None,
    };
    if t.contains("Use the Steam Mobile App to confirm") {
        return Some(prompt(
            "confirm",
            "Approve this sign-in in the Steam app on your phone.",
            None,
        ));
    }
    if t.contains("auth code sent to the email") {
        let at = t
            .split("email at ")
            .nth(1)
            .map(|s| s.trim_end_matches(':').trim().to_owned());
        let message = match at {
            Some(addr) if !addr.is_empty() => {
                format!("Enter the Steam Guard code Steam emailed to {addr}.")
            }
            _ => "Enter the Steam Guard code Steam emailed you.".into(),
        };
        return Some(prompt("code", &message, Some("email")));
    }
    if t.contains("2-factor auth code") || t.contains("2 factor auth code") {
        let message = if t.contains("incorrect") {
            "That code was wrong. Enter the current code from the Steam app."
        } else {
            "Enter the current Steam Guard code from the Steam app."
        };
        return Some(prompt("code", message, Some("authenticator")));
    }
    if t.contains("account password") {
        return Some(prompt(
            "password",
            "Steam asked for the password again: the remembered sign-in expired.",
            None,
        ));
    }
    None
}

/// Lines after which a pending prompt is answered (Steam moved on).
pub fn clears_prompt(line: &str) -> bool {
    [
        "Success!",
        "Got session token",
        "Processing depot",
        "Using app branch",
        "Got depot key",
        "Downloading depot",
        "Failed to authenticate",
        "Logging '",
    ]
    .iter()
    .any(|n| line.contains(n))
}

/// The line DepotDownloader prints above each QR code: the first one, and
/// each refresh ("The QR code has changed:").
pub fn starts_qr(line: &str) -> bool {
    line.contains("sign in with this QR code") || line.contains("The QR code has changed")
}

/// A line of QR text art: only full blocks and spaces, not empty.
pub fn is_qr_row(raw: &str) -> bool {
    !raw.is_empty() && raw.chars().all(|c| c == '█' || c == ' ')
}

/// Turn the QR text art into a module matrix (`1` = dark), dropping the
/// quiet zone; the UI draws its own margin. `None` when nothing is dark.
pub fn qr_matrix(rows: &[String]) -> Option<Vec<String>> {
    let grid: Vec<Vec<bool>> = rows
        .iter()
        .map(|r| {
            let chars: Vec<char> = r.chars().collect();
            chars.chunks(2).map(|pair| pair[0] == '█').collect()
        })
        .collect();
    let width = grid.iter().map(Vec::len).max().unwrap_or(0);
    let dark_row = |r: &Vec<bool>| r.iter().any(|&d| d);
    let top = grid.iter().position(dark_row)?;
    let bottom = grid.iter().rposition(dark_row)?;
    let col_dark = |c: usize| grid.iter().any(|r| r.get(c).copied().unwrap_or(false));
    let left = (0..width).find(|&c| col_dark(c))?;
    let right = (0..width).rev().find(|&c| col_dark(c))?;
    Some(
        grid[top..=bottom]
            .iter()
            .map(|r| {
                (left..=right)
                    .map(|c| {
                        if r.get(c).copied().unwrap_or(false) {
                            '1'
                        } else {
                            '0'
                        }
                    })
                    .collect()
            })
            .collect(),
    )
}

/// The account a QR scan logged into ("Success! Next time you can login
/// with -username NAME -remember-password instead of -qr.").
pub fn qr_account(line: &str) -> Option<String> {
    let rest = line.split("login with -username ").nth(1)?;
    let name = rest.split_whitespace().next()?;
    (!name.is_empty()).then(|| name.to_owned())
}

/// Depot → manifest pairs from a DepotDownloader run: "Processing depot
/// D" followed by "Manifest M (date)", or "Already have manifest M for
/// depot D.".
pub fn installed_manifests(lines: &[String]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut depot: Option<String> = None;
    let push = |d: String, m: String, out: &mut Vec<(String, String)>| {
        out.retain(|(od, _)| *od != d);
        out.push((d, m));
    };
    for line in lines {
        let l = line.trim();
        if let Some(d) = l.strip_prefix("Processing depot ") {
            depot = d.split_whitespace().next().map(str::to_owned);
        } else if let Some(rest) = l.strip_prefix("Already have manifest ") {
            // "M for depot D."
            let mut parts = rest.split_whitespace();
            if let (Some(m), Some(d)) = (parts.next(), parts.nth(2)) {
                push(d.trim_end_matches('.').to_owned(), m.to_owned(), &mut out);
            }
        } else if let Some(rest) = l.strip_prefix("Manifest ")
            && let Some(d) = depot.clone()
            && let Some((m, date)) = rest.split_once(' ')
            // "Manifest M (date)" only; not "Manifest M on disk did not match…".
            && date.starts_with('(')
            && !m.is_empty()
            && m.chars().all(|c| c.is_ascii_digit())
        {
            push(d, m.to_owned(), &mut out);
        }
    }
    out
}

/// Record a DepotDownloader install in Steam's appmanifest: set the build
/// id, the installed depot manifests, and a fully-installed state, keeping
/// everything else SteamCMD wrote. Creates a minimal manifest when there
/// is none (a fresh install).
pub fn patch_acf(
    existing: Option<&str>,
    build_id: Option<&str>,
    depots: &[(String, String)],
    now_unix: i64,
) -> String {
    let mut text = match existing {
        Some(t) if t.contains("\"AppState\"") => t.to_owned(),
        _ => format!(
            "\"AppState\"\n{{\n\t\"appid\"\t\t\"{APP_ID}\"\n\t\"Universe\"\t\t\"1\"\n\t\"name\"\t\t\
             \"Palworld Dedicated Server\"\n\t\"StateFlags\"\t\t\"4\"\n\t\"installdir\"\t\t\
             \"PalServer\"\n\t\"LastUpdated\"\t\t\"{now_unix}\"\n\t\"buildid\"\t\t\"0\"\n\t\
             \"InstalledDepots\"\n\t{{\n\t}}\n}}\n"
        ),
    };
    let set = |text: &mut String, key: &str, value: &str| {
        let re = regex::Regex::new(&format!(r#"("{key}"\s+")[^"]*(")"#)).expect("static regex");
        if re.is_match(text) {
            *text = re
                .replace(text, format!("${{1}}{value}${{2}}"))
                .into_owned();
        }
    };
    if let Some(b) = build_id {
        set(&mut text, "buildid", b);
    }
    set(&mut text, "StateFlags", "4");
    set(&mut text, "LastUpdated", &now_unix.to_string());
    for (depot, manifest) in depots {
        let re = regex::Regex::new(&format!(r#"("{depot}"\s*\{{\s*"manifest"\s+")\d+(")"#))
            .expect("static regex");
        if re.is_match(&text) {
            text = re
                .replace(&text, format!("${{1}}{manifest}${{2}}"))
                .into_owned();
        } else if let Some(at) = text
            .find("\"InstalledDepots\"")
            .and_then(|i| text[i..].find('{').map(|j| i + j + 1))
        {
            text.insert_str(
                at,
                &format!("\n\t\t\"{depot}\"\n\t\t{{\n\t\t\t\"manifest\"\t\t\"{manifest}\"\n\t\t}}"),
            );
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_never_stores_a_password_and_only_remembers_on_request() {
        let s = dd_script();
        assert!(s.contains("-app \"$APP\"") && s.contains("APP=2394010"));
        // The password only ever reaches DepotDownloader for this one run.
        assert!(!s.contains("$STEAM_PASSWORD\" >"));
        // A one-time login runs in a temp dir that is removed on exit.
        assert!(s.contains("trap 'rm -rf \"$base\"' EXIT"));
        // Sign-in mode writes no game files.
        assert!(s.contains("-manifest-only"));
    }

    #[test]
    fn prompts_are_recognised_without_trailing_newlines() {
        let email = detect_prompt(
            "STEAM GUARD! Please enter the auth code sent to the email at f***@example.com: ",
        )
        .unwrap();
        assert_eq!(email.kind, "code");
        assert_eq!(email.code_kind.as_deref(), Some("email"));
        assert!(email.message.contains("f***@example.com"));
        let totp = detect_prompt(
            "STEAM GUARD! Please enter your 2-factor auth code from your authenticator app: ",
        )
        .unwrap();
        assert_eq!(totp.code_kind.as_deref(), Some("authenticator"));
        let confirm =
            detect_prompt("STEAM GUARD! Use the Steam Mobile App to confirm your sign in...")
                .unwrap();
        assert_eq!(confirm.kind, "confirm");
        assert_eq!(
            detect_prompt("Enter account password for \"x\": ")
                .unwrap()
                .kind,
            "password"
        );
        assert!(detect_prompt("Connecting to Steam3... Done!").is_none());
        assert!(clears_prompt("Processing depot 2394012"));
    }

    #[test]
    fn qr_text_art_becomes_a_trimmed_matrix() {
        // Two blank quiet-zone rows, then a 3x3 pattern drawn with ██.
        let rows: Vec<String> = [
            "          ",
            "    ██  ██",
            "      ██  ",
            "    ██  ██",
            "          ",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert!(rows.iter().all(|r| is_qr_row(r)));
        assert!(!is_qr_row(""));
        assert!(!is_qr_row("The QR code has changed:"));
        assert_eq!(
            qr_matrix(&rows).unwrap(),
            vec!["101".to_owned(), "010".into(), "101".into()]
        );
        assert!(qr_matrix(&["    ".to_owned()]).is_none());
        assert!(starts_qr(
            "Use the Steam Mobile App to sign in with this QR code:"
        ));
        assert!(starts_qr("The QR code has changed:"));
    }

    #[test]
    fn the_scanned_account_and_installed_manifests_are_read() {
        assert_eq!(
            qr_account("Success! Next time you can login with -username palfan42 -remember-password instead of -qr.").as_deref(),
            Some("palfan42")
        );
        assert!(qr_account("Logging in with QR code...").is_none());
        let lines: Vec<String> = [
            "Processing depot 2394011",
            "Downloading depot 2394011 manifest",
            "Manifest 1836396121091905196 (12/15/2026 01:02:03)",
            "Processing depot 2394012",
            "Already have manifest 5555 for depot 2394012.",
            "Manifest 6666 on disk did not match the expected checksum",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            installed_manifests(&lines),
            vec![
                ("2394011".to_owned(), "1836396121091905196".to_owned()),
                ("2394012".to_owned(), "5555".to_owned()),
            ]
        );
    }

    #[test]
    fn acf_is_patched_in_place_or_created() {
        let existing = "\"AppState\"\n{\n\t\"appid\"\t\t\"2394010\"\n\t\"StateFlags\"\t\t\"6\"\n\t\"buildid\"\t\t\"25247047\"\n\t\"LastUpdated\"\t\t\"1\"\n\t\"InstalledDepots\"\n\t{\n\t\t\"2394011\"\n\t\t{\n\t\t\t\"manifest\"\t\t\"111\"\n\t\t\t\"size\"\t\t\"9\"\n\t\t}\n\t}\n}\n";
        let depots = vec![
            ("2394011".to_owned(), "1836396121091905196".to_owned()),
            ("2394012".to_owned(), "222".to_owned()),
        ];
        let out = patch_acf(Some(existing), Some("27199143"), &depots, 99);
        let dir = tempfile::tempdir().unwrap();
        let steamapps = dir.path().join("steamapps");
        std::fs::create_dir_all(&steamapps).unwrap();
        std::fs::write(steamapps.join("appmanifest_2394010.acf"), &out).unwrap();
        let v = super::super::version::installed(dir.path());
        assert_eq!(v.build_id.as_deref(), Some("27199143"));
        assert_eq!(v.manifest_id.as_deref(), Some("222"));
        assert!(out.contains("\"1836396121091905196\""));
        assert!(out.contains("\"StateFlags\"\t\t\"4\""));
        assert!(out.contains("\"size\"\t\t\"9\""), "other keys are kept");
        let fresh = patch_acf(None, Some("27199143"), &depots, 99);
        std::fs::write(steamapps.join("appmanifest_2394010.acf"), &fresh).unwrap();
        assert_eq!(
            super::super::version::installed(dir.path())
                .build_id
                .as_deref(),
            Some("27199143")
        );
    }

    #[test]
    fn output_failures_override_a_clean_exit() {
        assert!(output_failed(&[
            "App 2394010 was not completely downloaded.".into()
        ]));
        assert!(!output_failed(&["Total downloaded: 5 bytes".into()]));
    }
}
