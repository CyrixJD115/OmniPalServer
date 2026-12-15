//! The panel's own game-build update: SteamCMD run in a one-off container
//! of the game image, with the instance's `game/` directory mounted as
//! `/palworld`, while the game container is down.
//!
//! Why not psp's `UPDATE_ON_BOOT`: its `start.sh` deletes
//! `appmanifest_2394010.acf` *before* downloading, logs in anonymously
//! only, and on failure boots the old files anyway — so a failed update
//! silently erases the installed build id and reports nothing useful. A
//! fresh patch makes that common: Steam can refuse anonymous sessions the
//! new depot manifest ("Access Denied") for hours after a release. This job
//! never touches the manifest itself, logs in with the instance's Steam
//! account when one is configured (remembering the login between runs),
//! retries, and reports the real `content_log.txt` error.
//!
//! Everything here is pure (argv, script, diagnosis) so it is unit-tested;
//! the runner lives in `server::update`.

use serde::{Deserialize, Serialize};
use std::ffi::OsString;

use super::version::APP_ID;

/// Where the login cache directory is mounted inside the job container.
pub const LOGIN_CACHE_MOUNT: &str = "/home/steam/omnipal-login";
/// Where the panel-wide Steam sign-in store (DepotDownloader's remembered
/// login token, never a password) is mounted inside the job container.
pub const SESSION_MOUNT: &str = "/home/steam/omnipal-session";
/// Prefix of every line the job script itself prints.
pub const MARKER: &str = "[omnipal-update]";
/// The report error of a job a stop (or panel shutdown) cancelled.
pub const CANCELLED: &str = "the update was cancelled";
/// Seconds one SteamCMD attempt may take before `timeout` ends it.
pub const ATTEMPT_TIMEOUT_SECS: u64 = 40 * 60;

/// Runs as root: maps the image's `steam` user onto the panel's uid/gid
/// (as psp's `init.sh` does), then re-executes the job script (SteamCMD or
/// DepotDownloader) as `steam`. `su` without `-l` keeps the environment,
/// which carries the credentials and the second script; stdin passes
/// through for Steam Guard codes.
const ROOT_SCRIPT: &str = r#"set -u
exec 2>&1
want_uid="${PUID:-1000}"
want_gid="${PGID:-1000}"
if [ "$(id -u steam)" != "$want_uid" ] || [ "$(id -g steam)" != "$want_gid" ]; then
  groupmod -o -g "$want_gid" steam
  usermod -o -u "$want_uid" steam
  chown -R steam:steam /home/steam/steamcmd /home/steam/Steam 2>/dev/null
fi
mkdir -p /home/steam/omnipal-login /home/steam/omnipal-session
chown steam:steam /home/steam/omnipal-login /home/steam/omnipal-session
exec su steam -s /bin/bash -c 'exec bash -c "$OMNIPAL_JOB_SCRIPT"'
"#;

/// Runs as `steam`. Exit 0: updated; 10: every attempt failed; 20: Steam
/// refused the login (retrying would only trip its rate limit).
///
/// SteamCMD self-updates on its first run and drops the rest of that
/// command line, so a bare `+quit` warms it up first; `force_install_dir`
/// must precede the login.
const STEAMCMD_SCRIPT: &str = r#"set -u
exec 2>&1
APP=__APP__
STEAMCMD=/home/steam/steamcmd/steamcmd.sh
CACHE=/home/steam/omnipal-login
ACF="/palworld/steamapps/appmanifest_${APP}.acf"
say() { echo "[omnipal-update] $*"; }
# Where SteamCMD logs depends on the image: in psp's it is ~/.steam/steam/logs
# ("Logging directory: ..." in its banner), elsewhere next to steamcmd.sh.
content_log() {
  for f in /home/steam/.steam/steam/logs/content_log.txt /home/steam/Steam/logs/content_log.txt \
    /home/steam/steamcmd/logs/content_log.txt; do
    if [ -f "$f" ]; then echo "$f"; return; fi
  done
  echo /home/steam/.steam/steam/logs/content_log.txt
}
cd /home/steam || exit 1
if [ -n "${STEAM_USERNAME:-}" ]; then
  who="Steam account login"
  if [ -d "$CACHE/home" ]; then cp -a "$CACHE/home/." /home/steam/ 2>/dev/null || true; fi
  login=(+login "$STEAM_USERNAME" "$STEAM_PASSWORD")
  if [ -n "${STEAM_GUARD_CODE:-}" ]; then login+=("$STEAM_GUARD_CODE"); fi
else
  who="anonymous login"
  login=(+login anonymous)
fi
save_login() {
  [ -n "${STEAM_USERNAME:-}" ] || return 0
  find /home/steam -path "$CACHE" -prune -o -path /home/steam/server -prune -o -type f \
    \( -path '*/config/config.vdf' -o -name 'ssfn*' \) -print 2>/dev/null |
  while IFS= read -r f; do
    rel="${f#/home/steam/}"
    mkdir -p "$CACHE/home/$(dirname "$rel")" && cp -a "$f" "$CACHE/home/$rel"
  done
}
say "Updating SteamCMD itself"
"$STEAMCMD" +quit </dev/null >/dev/null 2>&1 || true
mkdir -p /palworld/steamapps
max="${OMNIPAL_ATTEMPTS:-3}"
attempt=1
while :; do
  say "Attempt ${attempt} of ${max}: app_update ${APP} validate (${who})"
  LOG=$(content_log)
  mark=0
  if [ -f "$LOG" ]; then mark=$(wc -l < "$LOG"); fi
  out=$(mktemp)
  timeout "${OMNIPAL_ATTEMPT_TIMEOUT:-2400}" "$STEAMCMD" +@sSteamCmdForcePlatformType windows \
    +force_install_dir /palworld "${login[@]}" +app_update "$APP" validate +quit </dev/null | tee "$out"
  rc=${PIPESTATUS[0]}
  if [ "$rc" -eq 0 ] && grep -q "Success! App '${APP}'" "$out"; then
    save_login
    say "RESULT ok buildid=$(grep -oP '"buildid"\s+"\K[0-9]+' "$ACF" 2>/dev/null | head -n1)"
    exit 0
  fi
  if [ "$rc" -eq 124 ]; then say "SteamCMD timed out after ${OMNIPAL_ATTEMPT_TIMEOUT:-2400}s"; fi
  say "SteamCMD exit code ${rc}"
  LOG=$(content_log)
  if [ -f "$LOG" ]; then
    tail -n +"$((mark + 1))" "$LOG" | grep -iE "denied|fail|error|invalid|cancel" | tail -n 8 |
      sed 's/^/[omnipal-update] content_log: /'
  fi
  if grep -qE "FAILED \(|Login Failure" "$out"; then
    rm -f "$out"
    say "RESULT login-refused"
    exit 20
  fi
  rm -f "$out"
  if [ "$attempt" -ge "$max" ]; then
    say "RESULT failed"
    exit 10
  fi
  pause=$((attempt * 45))
  say "Retrying in ${pause}s"
  sleep "$pause"
  attempt=$((attempt + 1))
done
"#;

/// The SteamCMD half of the job (as `steam`), passed in the environment.
pub fn steamcmd_script() -> String {
    STEAMCMD_SCRIPT.replace("__APP__", &APP_ID.to_string())
}

/// Steam account for downloads Steam refuses anonymous sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamLogin {
    pub username: String,
    pub password: String,
}

/// One job container (an update or a Steam sign-in), with host paths
/// already resolved by the caller.
#[derive(Clone, Debug)]
pub struct UpdateJob {
    /// Name of the one-off container (so it can be removed on cancel).
    pub container: String,
    pub image: String,
    /// Host-side path of the instance's `game/` directory (`None` for a
    /// sign-in, which touches no game files).
    pub game_host: Option<String>,
    /// Host-side path of the instance's panel-private SteamCMD login cache.
    pub login_cache_host: String,
    /// Host-side path of the panel-wide Steam sign-in store, mounted only
    /// into jobs that use or create the remembered sign-in.
    pub session_host: Option<String>,
    pub puid: u32,
    pub pgid: u32,
    pub attempts: u32,
    /// Keep stdin open (`docker run -i`) for Steam Guard codes.
    pub interactive: bool,
    /// Non-secret settings for the job script (`-e NAME=value`).
    pub settings: Vec<(String, String)>,
}

/// `docker run` argv for the job. Secrets never appear in it: the Steam
/// password, user name and guard code are passed as bare `-e NAME`, which
/// docker fills from the CLI process's own environment.
pub fn docker_args(job: &UpdateJob) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "run".into(),
        "--rm".into(),
        "--name".into(),
        job.container.clone().into(),
        "--entrypoint".into(),
        "bash".into(),
    ];
    if job.interactive {
        args.push("-i".into());
    }
    if let Some(game) = &job.game_host {
        args.push("-v".into());
        args.push(format!("{game}:/palworld").into());
    }
    args.push("-v".into());
    args.push(format!("{}:{LOGIN_CACHE_MOUNT}", job.login_cache_host).into());
    if let Some(session) = &job.session_host {
        args.push("-v".into());
        args.push(format!("{session}:{SESSION_MOUNT}").into());
    }
    let mut env = vec![
        ("PUID".to_owned(), job.puid.to_string()),
        ("PGID".to_owned(), job.pgid.to_string()),
        ("OMNIPAL_ATTEMPTS".to_owned(), job.attempts.to_string()),
        (
            "OMNIPAL_ATTEMPT_TIMEOUT".to_owned(),
            ATTEMPT_TIMEOUT_SECS.to_string(),
        ),
    ];
    env.extend(job.settings.iter().cloned());
    for (k, v) in env {
        args.push("-e".into());
        args.push(format!("{k}={v}").into());
    }
    for name in [
        "OMNIPAL_JOB_SCRIPT",
        "STEAM_USERNAME",
        "STEAM_PASSWORD",
        "STEAM_GUARD_CODE",
    ] {
        args.push("-e".into());
        args.push(name.into());
    }
    args.push(job.image.clone().into());
    args.push("-c".into());
    args.push(ROOT_SCRIPT.into());
    args
}

/// The environment the `docker` CLI process gets: the job script plus,
/// when an account is used, the credentials (`-e NAME` copies them into
/// the container; unset names are simply not passed).
pub fn process_env(
    script: String,
    login: Option<&SteamLogin>,
    guard_code: Option<&str>,
) -> Vec<(String, String)> {
    let mut env = vec![("OMNIPAL_JOB_SCRIPT".to_owned(), script)];
    if let Some(l) = login {
        env.push(("STEAM_USERNAME".into(), l.username.clone()));
        env.push(("STEAM_PASSWORD".into(), l.password.clone()));
        if let Some(code) = guard_code {
            env.push(("STEAM_GUARD_CODE".into(), code.to_owned()));
        }
    }
    env
}

/// SteamCMD colours its output (`ESC[0m` and friends); strip the escape
/// sequences so console lines and report errors are plain text.
pub fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                // CSI: parameters and intermediates up to a final byte @..~
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// The SteamCMD progress lines that arrive about once a second; the runner
/// relays them sparsely.
pub fn is_progress_line(line: &str) -> bool {
    line.contains("Update state (0x") && line.contains("progress:")
}

/// A Steam Guard code as Steam issues them: five letters or digits.
pub fn valid_guard_code(code: &str) -> bool {
    code.len() == 5 && code.chars().all(|c| c.is_ascii_alphanumeric())
}

/// What the panel remembers about the last update run (also reported by
/// `/server/version` and in the status snapshot).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateReport {
    /// RFC 3339.
    pub at: String,
    /// manual | on_start | install | auto
    pub trigger: String,
    pub ok: bool,
    pub from_build: Option<String>,
    pub to_build: Option<String>,
    /// anonymous | steam_account
    pub login: String,
    /// One-line reason when the run failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What to do about it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// The SteamCMD / content_log lines the diagnosis came from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<String>,
}

impl UpdateReport {
    /// One line for the console and action messages.
    pub fn summary(&self) -> String {
        let build = |b: &Option<String>| b.clone().unwrap_or_else(|| "none".into());
        if self.ok {
            if self.from_build == self.to_build {
                format!(
                    "Game files verified; build {} is current",
                    build(&self.to_build)
                )
            } else {
                format!(
                    "Game updated: build {} → {}",
                    build(&self.from_build),
                    build(&self.to_build)
                )
            }
        } else {
            format!(
                "Game update failed: {}",
                self.error
                    .as_deref()
                    .unwrap_or("unknown error")
                    .trim_end_matches('.')
            )
        }
    }
}

/// Turn the job's output into a one-line error, a hint, and the lines that
/// support them. `exit` is the job's exit code (`None`: killed/timed out).
pub fn diagnose(
    lines: &[String],
    exit: Option<i32>,
    logged_in: bool,
) -> (String, Option<String>, Vec<String>) {
    let has = |needles: &[&str]| {
        lines
            .iter()
            .find(|l| needles.iter().any(|n| l.contains(n)))
            .cloned()
    };
    let details: Vec<String> = lines
        .iter()
        .filter(|l| {
            l.contains("content_log:")
                || l.contains("Error!")
                || l.contains("ERROR!")
                || l.contains("FAILED")
                || l.contains("Login Failure")
                || l.contains("timed out")
                // DepotDownloader
                || l.contains("No manifest request code")
                || l.contains("Encountered 401")
                || l.contains("Unable to download manifest")
                || l.contains("Failed to authenticate")
                || l.contains("not completely downloaded")
                || l.contains("is incorrect")
                || l.contains("account password")
        })
        .map(|l| l.trim_start_matches(MARKER).trim().to_owned())
        .collect();
    let details = details[details.len().saturating_sub(12)..].to_vec();
    let denied = has(&["Access Denied"]).is_some_and(|l| l.to_lowercase().contains("manifest"))
        || has(&[
            "No manifest request code",
            "Encountered 401 for depot manifest",
        ])
        .is_some();
    if denied {
        let hint = if logged_in {
            "Steam refused this account the new depot manifest. Make sure the account can \
             download app 2394010 (Palworld Dedicated Server, free), then try again."
        } else {
            "Anonymous sessions are often refused a brand-new build for hours after a patch. \
             Update with a QR code or a one-time login, or have an administrator sign the \
             panel in with Steam under Settings › Game Updates (only Steam's \
             login token is kept), or retry later."
        };
        return (
            "Steam denied the depot manifest (Access Denied)".into(),
            Some(hint.into()),
            details,
        );
    }
    if has(&["account password"]).is_some() {
        return (
            "the remembered Steam sign-in was rejected or has expired".into(),
            Some("Sign the panel in with Steam again under Settings › Game Updates.".into()),
            details,
        );
    }
    if has(&["auth code you have provided is incorrect"]).is_some() {
        return (
            "Steam rejected the Steam Guard code".into(),
            Some("Start the update again and enter the current code.".into()),
            details,
        );
    }
    if has(&["Invalid Password", "InvalidPassword"]).is_some()
        || has(&["Failed to authenticate with Steam: InvalidPassword"]).is_some()
    {
        return (
            "Steam rejected the account name or password".into(),
            Some("Check the Steam login under Instances › Edit.".into()),
            details,
        );
    }
    if has(&[
        "Two-factor",
        "two-factor",
        "Steam Guard",
        "Account Logon Denied",
        "AccountLogonDenied",
        "InvalidLoginAuthCode",
    ])
    .is_some()
    {
        return (
            "Steam needs a Steam Guard code for this login".into(),
            Some(
                "Run Update now with the current Steam Guard code (Steam may just have emailed \
                 one). After one successful login the panel remembers it."
                    .into(),
            ),
            details,
        );
    }
    if let Some(line) = has(&["Failed to authenticate with Steam"]) {
        return (
            line.trim_start_matches(MARKER).trim().to_owned(),
            Some("Check the account name and password, then sign in again.".into()),
            details,
        );
    }
    if has(&["Rate Limit", "RateLimit"]).is_some() {
        return (
            "Steam is rate-limiting logins from this host".into(),
            Some("Wait about 30 minutes before trying again.".into()),
            details,
        );
    }
    if has(&[
        "Not enough disk space",
        "Disk write failure",
        "disk write failure",
    ])
    .is_some()
    {
        return (
            "SteamCMD could not write the game files (disk full or not writable)".into(),
            Some("Free disk space on the panel's data volume and try again.".into()),
            details,
        );
    }
    if exit.is_none() {
        return (
            "the update was cancelled or timed out".into(),
            None,
            details,
        );
    }
    if let Some(line) = has(&["state is 0x"]) {
        let text = line.trim_start_matches(MARKER).trim().to_owned();
        return (
            text,
            Some("See the details below; the SteamCMD content log lines say why.".into()),
            details,
        );
    }
    let last = details.last().cloned();
    (
        last.unwrap_or_else(|| format!("SteamCMD failed (exit code {})", exit.unwrap_or(-1))),
        None,
        details,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> UpdateJob {
        UpdateJob {
            container: "omnipal-x-steamcmd".into(),
            image: "omnipal-palworld:test".into(),
            game_host: Some("/data/instances/x/game".into()),
            login_cache_host: "/data/instances/x/steamcmd-login".into(),
            session_host: Some("/data/steam-session".into()),
            puid: 1000,
            pgid: 1000,
            attempts: 3,
            interactive: false,
            settings: vec![("OMNIPAL_DD_LOGIN".into(), "qr".into())],
        }
    }

    #[test]
    fn the_sign_in_store_is_mounted_only_when_asked_for() {
        let mut j = job();
        j.session_host = None;
        let args: Vec<String> = docker_args(&j)
            .into_iter()
            .map(|a| a.into_string().unwrap())
            .collect();
        assert!(
            !args
                .iter()
                .any(|a| a.ends_with(&format!(":{SESSION_MOUNT}")))
        );
    }

    #[test]
    fn argv_mounts_the_game_and_never_carries_secrets() {
        let args: Vec<String> = docker_args(&job())
            .into_iter()
            .map(|a| a.into_string().unwrap())
            .collect();
        assert_eq!(args[0], "run");
        assert!(args.contains(&"--rm".to_owned()));
        assert!(args.contains(&"/data/instances/x/game:/palworld".to_owned()));
        assert!(args.contains(&format!(
            "/data/instances/x/steamcmd-login:{LOGIN_CACHE_MOUNT}"
        )));
        assert!(args.contains(&format!("/data/steam-session:{SESSION_MOUNT}")));
        assert!(args.contains(&"OMNIPAL_DD_LOGIN=qr".to_owned()));
        assert!(
            !args.contains(&"-i".to_owned()),
            "stdin only when interactive"
        );
        // Secrets are inherited by name only.
        assert!(args.contains(&"STEAM_PASSWORD".to_owned()));
        assert!(!args.iter().any(|a| a.starts_with("STEAM_PASSWORD=")));
        // The image comes right before the shell's -c script.
        let image_at = args
            .iter()
            .position(|a| a == "omnipal-palworld:test")
            .unwrap();
        assert_eq!(args[image_at + 1], "-c");
    }

    #[test]
    fn credentials_go_to_the_process_env_only_when_configured() {
        let anon = process_env(steamcmd_script(), None, Some("ABCDE"));
        assert_eq!(anon.len(), 1, "anonymous: just the script");
        let login = SteamLogin {
            username: "u".into(),
            password: "p".into(),
        };
        let env = process_env(steamcmd_script(), Some(&login), Some("ABCDE"));
        assert!(env.contains(&("STEAM_PASSWORD".into(), "p".into())));
        assert!(env.contains(&("STEAM_GUARD_CODE".into(), "ABCDE".into())));
    }

    #[test]
    fn script_targets_the_dedicated_server_app_in_the_right_order() {
        let s = steamcmd_script();
        assert!(s.contains("APP=2394010"));
        // force_install_dir must come before the login.
        let dir = s.find("+force_install_dir").unwrap();
        let login = s.find("\"${login[@]}\" +app_update").unwrap();
        assert!(dir < login);
        // The installed manifest is never deleted by the panel's job.
        assert!(!s.contains("rm -f \"$ACF\"") && !s.contains("appmanifest_${APP}.acf\n  rm"));
    }

    #[test]
    fn access_denied_on_a_manifest_is_diagnosed_with_a_login_hint() {
        let lines = vec![
            "[omnipal-update] content_log: CDepotDownloadMgr::BYldRequestDepotManifest(App: 2394010, Depot: 2394011, Manifest: 1836396121091905196, branch: ): Failed to get manifest request code, 'Access Denied'".to_owned(),
            "Error! App '2394010' state is 0x6 after update job.".to_owned(),
        ];
        let (error, hint, details) = diagnose(&lines, Some(10), false);
        assert!(error.contains("Access Denied"));
        assert!(hint.unwrap().contains("QR code"));
        assert_eq!(details.len(), 2);
        let (_, hint, _) = diagnose(&lines, Some(10), true);
        assert!(hint.unwrap().contains("this account"));
    }

    #[test]
    fn depotdownloader_failures_are_named() {
        let denied = vec![
            "No manifest request code was returned for depot 2394011 from app 2394010, manifest 1836396121091905196".to_owned(),
            "Encountered 401 for depot manifest 2394011 1836396121091905196. Aborting.".to_owned(),
        ];
        let (error, hint, details) = diagnose(&denied, Some(1), false);
        assert!(error.contains("Access Denied"));
        assert!(hint.unwrap().contains("QR code"));
        assert_eq!(details.len(), 2);
        let expired = vec!["Enter account password for \"someone\": ".to_owned()];
        assert!(diagnose(&expired, None, true).0.contains("expired"));
        let auth = vec!["Failed to authenticate with Steam: InvalidPassword".to_owned()];
        assert!(diagnose(&auth, Some(1), true).0.contains("password"));
    }

    #[test]
    fn login_failures_and_bare_state_errors_are_named() {
        let guard =
            vec!["Logging in user 'u' to Steam Public...FAILED (Account Logon Denied)".to_owned()];
        assert!(diagnose(&guard, Some(20), true).0.contains("Steam Guard"));
        let pw = vec!["...FAILED (Invalid Password)".to_owned()];
        assert!(diagnose(&pw, Some(20), true).0.contains("password"));
        let state = vec!["Error! App '2394010' state is 0x202 after update job.".to_owned()];
        assert!(
            diagnose(&state, Some(10), false)
                .0
                .contains("state is 0x202")
        );
        assert!(diagnose(&[], None, false).0.contains("cancelled"));
        assert!(diagnose(&[], Some(10), false).0.contains("exit code 10"));
    }

    #[test]
    fn ansi_colour_codes_are_stripped() {
        assert_eq!(
            strip_ansi("\u{1b}[0mError! App '2394010' state is 0x6 after update job."),
            "Error! App '2394010' state is 0x6 after update job."
        );
        assert_eq!(strip_ansi("\u{1b}[1;36m**x**\u{1b}[0m"), "**x**");
        assert_eq!(strip_ansi("plain"), "plain");
    }

    #[test]
    fn script_finds_the_content_log_where_psp_steamcmd_writes_it() {
        // Seen live: "Logging directory: '/home/steam/.steam/steam/logs'".
        assert!(steamcmd_script().contains("/home/steam/.steam/steam/logs/content_log.txt"));
    }

    #[test]
    fn guard_codes_and_progress_lines() {
        assert!(valid_guard_code("F4K3Q"));
        assert!(!valid_guard_code("1234"));
        assert!(!valid_guard_code("12 45"));
        assert!(is_progress_line(
            " Update state (0x61) downloading, progress: 42.17 (1 / 2)"
        ));
        assert!(!is_progress_line("Success! App '2394010' fully installed."));
    }

    #[test]
    fn summaries_read_well() {
        let mut r = UpdateReport {
            ok: true,
            from_build: Some("25247047".into()),
            to_build: Some("27199143".into()),
            ..Default::default()
        };
        assert_eq!(r.summary(), "Game updated: build 25247047 → 27199143");
        r.to_build = r.from_build.clone();
        assert!(r.summary().contains("verified"));
        r.ok = false;
        r.error = Some("boom".into());
        assert_eq!(r.summary(), "Game update failed: boom");
        // No doubled period when the caller appends a sentence.
        r.error = Some("state is 0x6 after update job.".into());
        assert_eq!(
            r.summary(),
            "Game update failed: state is 0x6 after update job"
        );
    }
}
