//! opctl — one obvious command line for the OmniPal panel API: the same
//! operations agents perform over plain HTTP, wrapped for humans. Reads the
//! panel URL and bearer token from --url/--token or $OP_URL/$OP_TOKEN.
//!
//!     opctl login -u admin -p ...            # prints the token
//!     export OP_TOKEN=...
//!     opctl instances list                   # multi-instance registry
//!     opctl status                           # default instance status
//!     opctl start | stop | kill | restart | update
//!     opctl players                          # online (game REST API)
//!     opctl announce "Restart in 5 minutes"
//!     opctl save | shutdown 60 "Bye"
//!     opctl kick steam_7656… "Reason"
//!     opctl whitelist on | off | add steam_… | remove steam_…
//!     opctl settings get ServerName | settings set ServerName "My Server"
//!     opctl mods                             # UE4SS / logic / native mods
//!     opctl mods upload ./MyMod.zip          # auto-classified by content
//!     opctl saves                            # save worlds + active world
//!     opctl saves import ./world.zip         # import a zipped save (GUID auto-detected)
//!     opctl backup | backups list | backups restore <file>
//!     opctl backups native                   # Palworld's own rolling backups
//!     opctl backups export <id>              # …as a portable archive
//!     opctl backups restore-native <id>      # …copied back over the world
//!     opctl rest players                     # raw game REST API passthrough
//!     opctl routes                           # discovery aid
//!
//! Designed to run inside the panel container too:
//!     docker exec omnipal opctl status
//!
//! Add --json to print raw response JSON instead of the human formatting.
use clap::{Parser, Subcommand};
use serde_json::{Value, json};
use std::time::Duration;

const API_PREFIX: &str = "/api/v1";

#[derive(Parser)]
#[command(
    name = "opctl",
    bin_name = "opctl",
    version,
    about = "Command-line client for the OmniPal panel API (Palworld)",
    after_help = "Environment: OP_URL (default http://127.0.0.1:17754), OP_TOKEN (bearer token).\nInstance-scoped commands take -i/--instance (default: default).\nDiscover the full API at GET /api/v1 (route list) and /openapi.json."
)]
struct Cli {
    /// Panel base URL, without the /api/v1 prefix.
    #[arg(
        long,
        env = "OP_URL",
        value_name = "URL",
        default_value = "http://127.0.0.1:17754"
    )]
    url: String,
    /// Bearer token; falls back to $OP_TOKEN. `opctl login` mints one.
    #[arg(long, env = "OP_TOKEN", hide_env_values = true, value_name = "TOKEN")]
    token: Option<String>,
    /// Print raw JSON responses instead of human formatting.
    #[arg(long, global = true)]
    json: bool,
    /// Instance for runtime commands (status/start/players/settings/...).
    #[arg(short = 'i', long, global = true, default_value = "default")]
    instance: String,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List the panel's API routes (GET /api/v1).
    Routes,
    /// Exchange username + password for a bearer token.
    Login {
        #[arg(short = 'u', long)]
        username: String,
        #[arg(short = 'p', long)]
        password: String,
    },
    /// Instance registry operations.
    Instances {
        #[command(subcommand)]
        cmd: InstanceCmd,
    },
    /// Default-instance runtime operations (-i to scope another instance).
    #[command(flatten)]
    Runtime(RuntimeCmd),
    /// Game REST API proxy (info, players, metrics, settings, announce,
    /// save, shutdown, kick, ban, unban — as the game documents them).
    Rest {
        /// Game endpoint name, e.g. `info` or `metrics`.
        api: String,
        /// JSON body for POST endpoints, e.g. '{"message":"hi"}'.
        #[arg(default_value = "")]
        body: String,
    },
}

/// World-import subcommand for `opctl saves`.
#[derive(Subcommand, Clone)]
enum SavesCmd {
    /// Upload a zipped world (SaveGames/0/<GUID>/…, GUID auto-detected).
    /// It is added to the list; the active world does not change.
    Import {
        file: String,
        /// Replace the world if its GUID already exists (it is archived first).
        #[arg(long)]
        replace: bool,
    },
    /// Load another world, by friendly name or id. Stops a running server,
    /// archives the current world and starts again.
    Switch {
        world: String,
        /// Leave the server stopped afterwards.
        #[arg(long)]
        no_start: bool,
    },
    /// Set up a new world and load it. The current world is kept.
    New {
        name: String,
        /// Leave the server stopped afterwards.
        #[arg(long)]
        no_start: bool,
    },
    /// Give a world a friendly name.
    Rename { world: String, name: String },
}

/// The id of the world called `wanted` (a friendly name or an id).
async fn world_id(client: &Client, instance: &str, wanted: &str) -> anyhow::Result<String> {
    let body = client.get_scoped("/saves", instance).await?;
    let worlds = body["worlds"].as_array().cloned().unwrap_or_default();
    worlds
        .iter()
        .find(|w| w["id"] == wanted)
        .or_else(|| {
            worlds.iter().find(|w| {
                w["label"]
                    .as_str()
                    .is_some_and(|l| l.to_lowercase() == wanted.to_lowercase())
            })
        })
        .and_then(|w| w["id"].as_str().map(str::to_owned))
        .ok_or_else(|| anyhow::anyhow!("no world called '{wanted}' (see `opctl saves`)"))
}

/// `start_after` for a switch: left out, the server starts if it was up.
fn switch_body(key: &str, value: &str, no_start: bool) -> Value {
    let mut body = json!({ key: value });
    if no_start {
        body["start_after"] = json!(false);
    }
    body
}

/// All commands use the panel's parser and catalog.
#[derive(Subcommand, Clone)]
enum PalDefenderCmd {
    /// List forms supported by the panel and inspect RCON readiness.
    Commands,
    /// Find items, Pals, eggs, NPCs, technologies or locations.
    Lookup { kind: String, query: String },
    /// Parse a quoted command line or a JSON object without sending it.
    Preview { command: String },
    /// Send a reviewed command once. This affects the running game.
    Send {
        command: String,
        /// Acknowledge the effects of a destructive command.
        #[arg(long)]
        confirm: bool,
    },
}

fn command_body(input: &str, confirm: bool) -> anyhow::Result<Value> {
    let mut body = if input.trim_start().starts_with('{') {
        serde_json::from_str(input)?
    } else {
        json!({ "command": input })
    };
    // A pasted body must never provide its own confirmation.
    body["confirm"] = json!(confirm);
    Ok(body)
}

/// The day-to-day runtime commands, all instance-scoped.
#[derive(Subcommand, Clone)]
enum RuntimeCmd {
    /// PalDefender catalog, previews and RCON execution.
    #[command(alias = "pd", name = "paldefender")]
    PalDefender {
        #[command(subcommand)]
        cmd: PalDefenderCmd,
    },
    /// Container status, build id, and REST health.
    Status,
    /// Start the game container.
    Start,
    /// Stop gracefully (REST save + shutdown countdown, then docker stop).
    Stop,
    /// Restart the container.
    Restart,
    /// Kill the container without a graceful stop.
    Kill,
    /// Stop, update the game build (automatic Steam login), start; never a plain restart.
    Update,
    /// Announce an in-game message.
    Announce {
        /// The message (one line).
        #[arg(allow_hyphen_values = true, trailing_var_arg = true)]
        message: Vec<String>,
    },
    /// Save the world.
    Save,
    /// Graceful shutdown with an in-game countdown.
    Shutdown {
        /// Countdown seconds.
        #[arg(default_value = "60")]
        seconds: u64,
        /// Message broadcast during the countdown.
        #[arg(default_value = "Server is shutting down.")]
        #[arg(allow_hyphen_values = true, trailing_var_arg = true)]
        message: Vec<String>,
    },
    /// Online players (game REST API).
    Players,
    /// Persistent player history, whitelist, and ban ledger.
    Known,
    /// Kick a player (userId or known name).
    Kick {
        target: String,
        #[arg(default_value = "Kicked by an administrator")]
        #[arg(allow_hyphen_values = true, trailing_var_arg = true)]
        reason: Vec<String>,
    },
    /// Ban a player (game ban + panel ledger).
    Ban {
        target: String,
        #[arg(default_value = "Banned by an administrator")]
        #[arg(allow_hyphen_values = true, trailing_var_arg = true)]
        reason: Vec<String>,
    },
    /// Unban a player by userId.
    Unban { userid: String },
    /// Whitelist operations (Palworld has no native whitelist; the panel
    /// polls the game REST API and kicks players not on this list).
    Whitelist {
        #[command(subcommand)]
        cmd: WhitelistCmd,
    },
    /// PalWorldSettings.ini operations.
    Settings {
        #[command(subcommand)]
        cmd: SettingsCmd,
    },
    /// Engine.ini tuning (tick rate, net speeds).
    Engine {
        #[command(subcommand)]
        cmd: EngineCmd,
    },
    /// UE4SS / logic / native mod operations.
    Mods {
        #[command(subcommand)]
        cmd: ModsCmd,
    },
    /// Save worlds and the active world.
    Saves {
        /// Import a zipped world into the instance (GUID auto-detected).
        #[command(subcommand)]
        cmd: Option<SavesCmd>,
    },
    /// Backup operations.
    Backups {
        #[command(subcommand)]
        cmd: BackupCmd,
    },
}

#[derive(Subcommand, Clone)]
enum WhitelistCmd {
    /// Show the whitelist document.
    Show,
    /// Enable enforcement.
    On,
    /// Disable enforcement.
    Off,
    /// Add an entry (userId and/or name).
    Add {
        #[arg(long)]
        userid: Option<String>,
        #[arg(long)]
        name: Option<String>,
    },
    /// Remove an entry (by userId or name).
    Remove {
        #[arg(long)]
        userid: Option<String>,
        #[arg(long)]
        name: Option<String>,
    },
}

#[derive(Subcommand, Clone)]
enum SettingsCmd {
    /// Show every world setting (typed, with defaults and warnings).
    Show,
    /// Show one setting's current value.
    Get { key: String },
    /// Set one setting (validated; applied at next container start).
    Set { key: String, value: String },
    /// Raw PalWorldSettings.ini text.
    Raw,
    /// Replace PalWorldSettings.ini from a file (`-` for stdin).
    RawSet { file: String },
}

#[derive(Subcommand, Clone)]
enum EngineCmd {
    /// Show the Engine.ini keys (typed) and raw text.
    Show,
    /// Set one key: opctl engine set /script/engine.engine NetServerMaxTickRate 30
    Set {
        section: String,
        key: String,
        value: String,
    },
    /// Raw Engine.ini text.
    Raw,
}

#[derive(Subcommand, Clone)]
enum ModsCmd {
    /// List UE4SS, logic (.pak), and native mods.
    List,
    /// Enable or disable a UE4SS mod.
    Enable {
        name: String,
        #[arg(default_value_t = true)]
        enabled: bool,
    },
    /// Remove a mod: opctl mods delete script MyMod | logic Big.pak | native PalDefender
    Delete { kind: String, name: String },
    /// Upload a mod archive (zip/pak/dll); classified by content.
    Upload { file: String },
}

#[derive(Subcommand, Clone)]
enum BackupCmd {
    /// List panel-made archives.
    List,
    /// List Palworld's own rolling backups (the game keeps ~30, ~7 days).
    Native,
    /// Create a backup now (REST save, then archive the live save tree).
    Create {
        #[arg(long, default_value = "manual")]
        tag: String,
    },
    /// Export one of Palworld's own backups as a portable archive.
    Export {
        /// Snapshot id from `backups native` (e.g. 0/<world>/backup/world/Dated_…).
        id: String,
        #[arg(long, default_value = "native")]
        tag: String,
    },
    /// Restore an archive over the save tree (stops the server).
    Restore {
        filename: String,
        /// Start the server afterwards.
        #[arg(long, default_value_t = true)]
        start_after: bool,
    },
    /// Copy one of Palworld's own backups back over its world (stops the server).
    RestoreNative {
        /// Snapshot id from `backups native`.
        id: String,
        /// Start the server afterwards.
        #[arg(long, default_value_t = true)]
        start_after: bool,
    },
    /// Move an archive to trash.
    Delete { filename: String },
    /// Backup settings + scheduler status.
    Settings,
}

#[derive(Subcommand)]
enum InstanceCmd {
    /// List instances you can access.
    List,
    /// Show one instance's summary.
    Status { id: String },
    /// Start an instance.
    Start { id: String },
    /// Stop an instance gracefully.
    Stop { id: String },
    /// Restart an instance.
    Restart { id: String },
    /// Kill an instance without a graceful stop.
    Kill { id: String },
    /// Create an instance (game port auto-picked with port 0).
    Create {
        name: String,
        /// Game (UDP) port; 0 = auto.
        #[arg(long, default_value_t = 0)]
        port: u16,
        /// Memory limit MiB.
        #[arg(long)]
        memory_mb: Option<u64>,
        /// CPU limit.
        #[arg(long)]
        cpus: Option<f64>,
    },
    /// Delete an instance (?confirm=yes; --keep-data keeps files).
    Delete {
        id: String,
        #[arg(long)]
        keep_data: bool,
    },
}

#[tokio::main]
async fn main() {
    // A closed pipe (`opctl routes | head`) must exit quietly, not panic on
    // a failed stdout write — restore the default SIGPIPE disposition.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    let cli = Cli::parse();
    if let Err(e) = run(cli).await {
        eprintln!("opctl: {e:#}");
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> anyhow::Result<()> {
    let client = Client::new(&cli.url, cli.token.clone())?;
    match cli.cmd {
        Cmd::Routes => {
            let list = client.get("").await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&list)?);
                return Ok(());
            }
            let Value::Array(routes) = list else {
                anyhow::bail!("route list response was not an array");
            };
            for route in routes {
                println!(
                    "{:6} {}  {}",
                    route["method"].as_str().unwrap_or_default(),
                    route["path"].as_str().unwrap_or_default(),
                    route["summary"].as_str().unwrap_or_default()
                );
            }
        }
        Cmd::Login { username, password } => {
            let body = client
                .post(
                    "/auth/login",
                    json!({"username": username, "password": password}),
                )
                .await?;
            let token = body["token"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("login response had no token"))?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&body)?);
            } else {
                println!("{token}");
                eprintln!("# Store the returned token in OP_TOKEN.");
            }
        }
        Cmd::Instances { cmd } => match cmd {
            InstanceCmd::List => {
                let list = client.get("/instances").await?;
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&list)?);
                    return Ok(());
                }
                let Value::Array(instances) = list else {
                    anyhow::bail!("instances response was not an array");
                };
                let rows: Vec<[String; 7]> = instances
                    .iter()
                    .map(|i| {
                        [
                            i["id"].as_str().unwrap_or_default().to_owned(),
                            i["name"].as_str().unwrap_or_default().to_owned(),
                            i["status"].as_str().unwrap_or_default().to_owned(),
                            i["port"].as_u64().map_or(String::new(), |p| p.to_string()),
                            i["query_port"]
                                .as_u64()
                                .map_or(String::new(), |p| p.to_string()),
                            i["usage"]["players"]
                                .as_u64()
                                .map_or("-".into(), |p| p.to_string()),
                            i["owner"].as_str().unwrap_or_default().to_owned(),
                        ]
                    })
                    .collect();
                print_table(
                    &["ID", "NAME", "STATUS", "GAME", "QUERY", "PLAYERS", "OWNER"],
                    &rows,
                );
            }
            InstanceCmd::Status { id } => {
                let body = client.get(&format!("/instances/{id}")).await?;
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&body)?);
                } else {
                    print_value(&body, 0);
                }
            }
            InstanceCmd::Start { id } => instance_action(&client, &id, "start", cli.json).await?,
            InstanceCmd::Stop { id } => instance_action(&client, &id, "stop", cli.json).await?,
            InstanceCmd::Restart { id } => {
                instance_action(&client, &id, "restart", cli.json).await?
            }
            InstanceCmd::Kill { id } => instance_action(&client, &id, "kill", cli.json).await?,
            InstanceCmd::Create {
                name,
                port,
                memory_mb,
                cpus,
            } => {
                let mut body = json!({"name": name, "port": port});
                if let Some(memory_mb) = memory_mb {
                    body["memory_mb"] = json!(memory_mb);
                }
                if let Some(cpus) = cpus {
                    body["cpus"] = json!(cpus);
                }
                let body = client.post("/instances", body).await?;
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&body)?);
                } else {
                    println!(
                        "created {} ({}) on port {}",
                        body["id"].as_str().unwrap_or("?"),
                        body["name"].as_str().unwrap_or("?"),
                        body["port"].as_u64().unwrap_or(0)
                    );
                }
            }
            InstanceCmd::Delete { id, keep_data } => {
                let suffix = if keep_data { "&keep_data=1" } else { "" };
                let body = client
                    .delete(&format!("/instances/{id}?confirm=yes{suffix}"))
                    .await?;
                println!("{}", body["message"].as_str().unwrap_or("deleted"));
            }
        },
        Cmd::Rest { api, body } => {
            let body = if body.trim().is_empty() {
                client
                    .get_scoped(&format!("/server/rest/{api}"), &cli.instance)
                    .await?
            } else {
                let parsed: Value = serde_json::from_str(&body)
                    .map_err(|e| anyhow::anyhow!("--body must be JSON: {e}"))?;
                client
                    .post_scoped(&format!("/server/rest/{api}"), &cli.instance, parsed)
                    .await?
            };
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&body)?);
            } else {
                print_value(&body, 0);
            }
        }
        Cmd::Runtime(cmd) => runtime(&client, cmd, &cli.instance, cli.json).await?,
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
async fn runtime(
    client: &Client,
    cmd: RuntimeCmd,
    instance: &str,
    json_mode: bool,
) -> anyhow::Result<()> {
    let scope = format!("X-Instance: {instance}");
    match cmd {
        RuntimeCmd::PalDefender { cmd } => {
            let result = match cmd {
                PalDefenderCmd::Commands => {
                    client.get_scoped("/paldefender/commands", instance).await?
                }
                PalDefenderCmd::Lookup { kind, query } => {
                    let request = client
                        .http
                        .get(client.endpoint("/paldefender/catalog"))
                        .query(&[("kind", kind), ("q", query)])
                        .header("X-Instance", instance);
                    client.send(client.auth(request)).await?
                }
                PalDefenderCmd::Preview { command } => {
                    client
                        .post_scoped(
                            "/paldefender/command/preview",
                            instance,
                            command_body(&command, false)?,
                        )
                        .await?
                }
                PalDefenderCmd::Send { command, confirm } => {
                    client
                        .post_scoped(
                            "/paldefender/command",
                            instance,
                            command_body(&command, confirm)?,
                        )
                        .await?
                }
            };
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{scope}");
                print_value(&result, 0);
            }
        }
        RuntimeCmd::Status => {
            let body = client.get_scoped("/server/status", instance).await?;
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&body)?);
            } else {
                let status = body["status"].as_str().unwrap_or("?");
                println!("status:    {status}");
                println!(
                    "uptime:    {}s",
                    body["uptime"].as_f64().unwrap_or(0.0) as u64
                );
                if let Some(build) = body["build_id"].as_str() {
                    println!("build:     {build}");
                }
                println!("container: {}", body["container"].as_str().unwrap_or("?"));
                println!(
                    "rest:      {}",
                    if body["rest_ok"].as_bool().unwrap_or(false) {
                        "ok"
                    } else {
                        "unavailable"
                    }
                );
                println!("crashes:   {}", body["crash_count"].as_u64().unwrap_or(0));
            }
        }
        RuntimeCmd::Start => runtime_action(client, instance, "start", json_mode).await?,
        RuntimeCmd::Stop => runtime_action(client, instance, "stop", json_mode).await?,
        RuntimeCmd::Restart => runtime_action(client, instance, "restart", json_mode).await?,
        RuntimeCmd::Kill => runtime_action(client, instance, "kill", json_mode).await?,
        RuntimeCmd::Update => runtime_action(client, instance, "update", json_mode).await?,
        RuntimeCmd::Announce { message } => {
            let message = message.join(" ");
            if message.trim().is_empty() {
                anyhow::bail!("usage: opctl announce <message>");
            }
            let body = client
                .post_scoped("/console/announce", instance, json!({"message": message}))
                .await?;
            done(&body, json_mode, &scope)?;
        }
        RuntimeCmd::Save => {
            let body = client
                .post_scoped("/server/rest/save", instance, json!({}))
                .await?;
            done(&body, json_mode, &scope)?;
        }
        RuntimeCmd::Shutdown { seconds, message } => {
            let message = message.join(" ");
            let body = client
                .post_scoped(
                    "/server/rest/shutdown",
                    instance,
                    json!({"waittime": seconds, "message": message}),
                )
                .await?;
            done(&body, json_mode, &scope)?;
        }
        RuntimeCmd::Players => {
            let body = client.get_scoped("/players/", instance).await?;
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&body)?);
                return Ok(());
            }
            if body["rest_ok"] != json!(true) {
                anyhow::bail!(
                    "{}",
                    body["error"]
                        .as_str()
                        .unwrap_or("game REST API unavailable")
                );
            }
            println!("count: {}", body["count"].as_u64().unwrap_or(0));
            for player in body["players"].as_array().cloned().unwrap_or_default() {
                println!(
                    "{}  {}  lvl {}  ping {}",
                    player["user_id"].as_str().unwrap_or("?"),
                    player["name"].as_str().unwrap_or("?"),
                    player["level"].as_u64().unwrap_or(0),
                    player["ping"].as_f64().unwrap_or(0.0) as u64,
                );
            }
        }
        RuntimeCmd::Known => {
            let body = client.get_scoped("/players/known", instance).await?;
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&body)?);
                return Ok(());
            }
            for player in body["players"].as_array().cloned().unwrap_or_default() {
                println!(
                    "{}  {}  sessions {}  playtime {}s  wl:{} ban:{}",
                    player["key"].as_str().unwrap_or("?"),
                    player["name"].as_str().unwrap_or("?"),
                    player["sessions"].as_u64().unwrap_or(0),
                    player["playtime_secs"].as_u64().unwrap_or(0),
                    player["whitelisted"].as_bool().unwrap_or(false),
                    player["banned"].as_bool().unwrap_or(false),
                );
            }
            println!(
                "whitelist: {} ({} entries)",
                body["whitelist"]["enabled"].as_bool().unwrap_or(false),
                body["whitelist"]["entries"].as_array().map_or(0, Vec::len),
            );
            println!("bans: {}", body["bans"].as_array().map_or(0, Vec::len));
        }
        RuntimeCmd::Kick { target, reason } => {
            let body = client
                .post_scoped(
                    "/players/action",
                    instance,
                    json!({"action": "kick", "target": target, "reason": reason.join(" ")}),
                )
                .await?;
            done(&body, json_mode, &scope)?;
        }
        RuntimeCmd::Ban { target, reason } => {
            let body = client
                .post_scoped(
                    "/players/action",
                    instance,
                    json!({"action": "ban", "target": target, "reason": reason.join(" ")}),
                )
                .await?;
            done(&body, json_mode, &scope)?;
        }
        RuntimeCmd::Unban { userid } => {
            let body = client
                .delete_scoped(&format!("/players/bans/{userid}"), instance)
                .await?;
            done(&body, json_mode, &scope)?;
        }
        RuntimeCmd::Whitelist { cmd } => match cmd {
            WhitelistCmd::Show => {
                let body = client.get_scoped("/whitelist", instance).await?;
                if json_mode {
                    println!("{}", serde_json::to_string_pretty(&body)?);
                } else {
                    print_value(&body, 0);
                }
            }
            WhitelistCmd::On | WhitelistCmd::Off => {
                let enabled = matches!(cmd, WhitelistCmd::On);
                let body = client
                    .put_scoped("/whitelist", instance, json!({"enabled": enabled}))
                    .await?;
                done(&body, json_mode, &scope)?;
            }
            WhitelistCmd::Add { userid, name } => {
                let mut body = json!({});
                if let Some(userid) = userid {
                    body["userid"] = json!(userid);
                }
                if let Some(name) = name {
                    body["name"] = json!(name);
                }
                let body = client
                    .post_scoped("/whitelist/entries", instance, body)
                    .await?;
                done(&body, json_mode, &scope)?;
            }
            WhitelistCmd::Remove { userid, name } => {
                let mut body = json!({});
                if let Some(userid) = userid {
                    body["userid"] = json!(userid);
                }
                if let Some(name) = name {
                    body["name"] = json!(name);
                }
                let body = client
                    .post_scoped("/whitelist/entries/delete", instance, body)
                    .await?;
                done(&body, json_mode, &scope)?;
            }
        },
        RuntimeCmd::Settings { cmd } => match cmd {
            SettingsCmd::Show => {
                let body = client.get_scoped("/worldsettings", instance).await?;
                if json_mode {
                    println!("{}", serde_json::to_string_pretty(&body)?);
                    return Ok(());
                }
                for warning in body["warnings"].as_array().cloned().unwrap_or_default() {
                    println!("warning: {}", warning.as_str().unwrap_or_default());
                }
                for entry in body["entries"].as_array().cloned().unwrap_or_default() {
                    println!(
                        "{} = {}",
                        entry["key"].as_str().unwrap_or("?"),
                        entry["value"]
                    );
                }
            }
            SettingsCmd::Get { key } => {
                let body = client.get_scoped("/worldsettings", instance).await?;
                let entry = body["entries"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .find(|e| e["key"] == json!(key))
                    .ok_or_else(|| anyhow::anyhow!("unknown setting '{key}'"))?;
                if json_mode {
                    println!("{}", serde_json::to_string_pretty(&entry)?);
                } else {
                    println!(
                        "{} = {} (default {})",
                        key, entry["value"], entry["default"]
                    );
                }
            }
            SettingsCmd::Set { key, value } => {
                let parsed: Value = serde_json::from_str(&value).unwrap_or(json!(value));
                let body = client
                    .put_scoped(
                        &format!("/worldsettings/{key}"),
                        instance,
                        json!({"value": parsed}),
                    )
                    .await?;
                done(&body, json_mode, &scope)?;
            }
            SettingsCmd::Raw => {
                let text = client
                    .get_text_scoped("/worldsettings/raw", instance)
                    .await?;
                println!("{text}");
            }
            SettingsCmd::RawSet { file } => {
                let text = if file == "-" {
                    use std::io::Read;
                    let mut buf = String::new();
                    std::io::stdin().read_to_string(&mut buf)?;
                    buf
                } else {
                    std::fs::read_to_string(&file)?
                };
                let body = client
                    .put_scoped("/worldsettings/raw", instance, json!({"text": text}))
                    .await?;
                done(&body, json_mode, &scope)?;
            }
        },
        RuntimeCmd::Engine { cmd } => match cmd {
            EngineCmd::Show => {
                let body = client.get_scoped("/engine", instance).await?;
                if json_mode {
                    println!("{}", serde_json::to_string_pretty(&body)?);
                } else {
                    print_value(&body, 0);
                }
            }
            EngineCmd::Raw => {
                let text = client
                    .get_text_scoped("/engine?format=text", instance)
                    .await?;
                println!("{text}");
            }
            EngineCmd::Set {
                section,
                key,
                value,
            } => {
                let parsed: Value = serde_json::from_str(&value).unwrap_or(json!(value));
                let body = client
                    .put_scoped(
                        "/engine",
                        instance,
                        json!({"section": section, "key": key, "value": parsed}),
                    )
                    .await?;
                done(&body, json_mode, &scope)?;
            }
        },
        RuntimeCmd::Mods { cmd } => match cmd {
            ModsCmd::List => {
                let body = client.get_scoped("/mods", instance).await?;
                if json_mode {
                    println!("{}", serde_json::to_string_pretty(&body)?);
                    return Ok(());
                }
                let ue4ss = &body["ue4ss"];
                println!(
                    "UE4SS: {} (v{})",
                    if ue4ss["installed"].as_bool().unwrap_or(false) {
                        "installed"
                    } else {
                        "missing"
                    },
                    ue4ss["version"].as_str().unwrap_or("?"),
                );
                for m in ue4ss["mods"].as_array().cloned().unwrap_or_default() {
                    println!(
                        "  script  {} [{}]",
                        m["name"].as_str().unwrap_or("?"),
                        if m["enabled"].as_bool().unwrap_or(false) {
                            "on"
                        } else {
                            "off"
                        },
                    );
                }
                for m in body["logic"].as_array().cloned().unwrap_or_default() {
                    println!("  logic   {}", m["name"].as_str().unwrap_or("?"));
                }
                for m in body["native"].as_array().cloned().unwrap_or_default() {
                    println!("  native  {}", m["name"].as_str().unwrap_or("?"));
                }
            }
            ModsCmd::Enable { name, enabled } => {
                let body = client
                    .post_scoped(
                        "/mods/enable",
                        instance,
                        json!({"name": name, "enabled": enabled}),
                    )
                    .await?;
                done(&body, json_mode, &scope)?;
            }
            ModsCmd::Delete { kind, name } => {
                let body = client
                    .post_scoped(
                        "/mods/delete",
                        instance,
                        json!({"kind": kind, "name": name}),
                    )
                    .await?;
                done(&body, json_mode, &scope)?;
            }
            ModsCmd::Upload { file } => {
                let bytes = std::fs::read(&file)?;
                let filename = std::path::Path::new(&file)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "mod.zip".into());
                let part = reqwest::multipart::Part::bytes(bytes).file_name(filename);
                let form = reqwest::multipart::Form::new().part("file", part);
                let body = client
                    .post_multipart_scoped("/mods/upload", instance, form)
                    .await?;
                done(&body, json_mode, &scope)?;
            }
        },
        RuntimeCmd::Saves { cmd } => {
            match &cmd {
                Some(SavesCmd::Switch { world, no_start }) => {
                    let id = world_id(client, instance, world).await?;
                    let body = client
                        .post_scoped("/saves/switch", instance, switch_body("id", &id, *no_start))
                        .await?;
                    return done(&body, json_mode, &scope);
                }
                Some(SavesCmd::New { name, no_start }) => {
                    let body = client
                        .post_scoped(
                            "/saves/create",
                            instance,
                            switch_body("name", name, *no_start),
                        )
                        .await?;
                    return done(&body, json_mode, &scope);
                }
                Some(SavesCmd::Rename { world, name }) => {
                    let id = world_id(client, instance, world).await?;
                    let body = client
                        .put_scoped(&format!("/saves/{id}"), instance, json!({ "name": name }))
                        .await?;
                    return done(&body, json_mode, &scope);
                }
                _ => {}
            }
            if let Some(SavesCmd::Import { file, replace }) = cmd {
                let bytes = std::fs::read(&file)?;
                let filename = std::path::Path::new(&file)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "world.zip".into());
                let part = reqwest::multipart::Part::bytes(bytes).file_name(filename);
                let form = reqwest::multipart::Form::new().part("file", part);
                let body = client
                    .post_multipart_scoped(
                        if replace {
                            "/saves/import?replace=1"
                        } else {
                            "/saves/import"
                        },
                        instance,
                        form,
                    )
                    .await?;
                done(&body, json_mode, &scope)?;
                return Ok(());
            }
            let body = client.get_scoped("/saves", instance).await?;
            if json_mode {
                println!("{}", serde_json::to_string_pretty(&body)?);
                return Ok(());
            }
            println!(
                "active world: {}",
                body["active"].as_str().unwrap_or("(server default)")
            );
            for world in body["worlds"].as_array().cloned().unwrap_or_default() {
                println!(
                    "{}  {}  players {}  {} MB{}",
                    world["id"].as_str().unwrap_or("?"),
                    world["label"]
                        .as_str()
                        .or(world["name"].as_str())
                        .unwrap_or("?"),
                    world["player_files"].as_u64().unwrap_or(0),
                    world["size_bytes"].as_u64().unwrap_or(0) / (1024 * 1024),
                    if world["has_world_option"].as_bool().unwrap_or(false) {
                        "  [WorldOption.sav overrides PalWorldSettings.ini]"
                    } else {
                        ""
                    },
                );
                for player in world["players"].as_array().cloned().unwrap_or_default() {
                    println!(
                        "    {}  lvl {}",
                        player["name"]
                            .as_str()
                            .unwrap_or(player["file"].as_str().unwrap_or("?")),
                        player["level"].as_u64().unwrap_or(0),
                    );
                }
            }
        }
        RuntimeCmd::Backups { cmd } => match cmd {
            BackupCmd::List => {
                let body = client.get_scoped("/backups", instance).await?;
                if json_mode {
                    println!("{}", serde_json::to_string_pretty(&body)?);
                    return Ok(());
                }
                for backup in body["backups"].as_array().cloned().unwrap_or_default() {
                    println!(
                        "{}  {} MB  {}",
                        backup["filename"].as_str().unwrap_or("?"),
                        backup["size_bytes"].as_u64().unwrap_or(0) / (1024 * 1024),
                        backup["modified"].as_str().unwrap_or("?"),
                    );
                }
            }
            BackupCmd::Create { tag } => {
                let body = client
                    .post_scoped("/backups/create", instance, json!({"tag": tag}))
                    .await?;
                done(&body, json_mode, &scope)?;
            }
            BackupCmd::Restore {
                filename,
                start_after,
            } => {
                let body = client
                    .post_scoped(
                        &format!("/backups/{filename}/restore"),
                        instance,
                        json!({"start_after": start_after}),
                    )
                    .await?;
                done(&body, json_mode, &scope)?;
            }
            BackupCmd::Native => {
                let body = client.get_scoped("/backups/native", instance).await?;
                if json_mode {
                    println!("{}", serde_json::to_string_pretty(&body)?);
                    return Ok(());
                }
                let on = body["enabled"].as_bool().unwrap_or(true);
                println!(
                    "Palworld backups: {} ({}), world {}",
                    body["total"].as_u64().unwrap_or(0),
                    if on { "enabled" } else { "DISABLED" },
                    body["active_world"].as_str().unwrap_or("?")
                );
                for backup in body["backups"].as_array().cloned().unwrap_or_default() {
                    println!(
                        "{}  {} MB  {}  {}{}",
                        backup["id"].as_str().unwrap_or("?"),
                        backup["bytes"].as_u64().unwrap_or(0) / (1024 * 1024),
                        backup["created"].as_str().unwrap_or("?"),
                        backup["kind"].as_str().unwrap_or("?"),
                        if backup["active"].as_bool().unwrap_or(false) {
                            "  [active world]"
                        } else {
                            ""
                        }
                    );
                }
            }
            BackupCmd::Export { id, tag } => {
                let body = client
                    .post_scoped(
                        "/backups/native/export",
                        instance,
                        json!({"id": id, "tag": tag}),
                    )
                    .await?;
                done(&body, json_mode, &scope)?;
            }
            BackupCmd::RestoreNative { id, start_after } => {
                let body = client
                    .post_scoped(
                        "/backups/native/restore",
                        instance,
                        json!({"id": id, "start_after": start_after}),
                    )
                    .await?;
                done(&body, json_mode, &scope)?;
            }
            BackupCmd::Delete { filename } => {
                let body = client
                    .delete_scoped(&format!("/backups/{filename}"), instance)
                    .await?;
                done(&body, json_mode, &scope)?;
            }
            BackupCmd::Settings => {
                let settings = client.get_scoped("/backups/settings", instance).await?;
                let scheduler = client.get_scoped("/backups/scheduler", instance).await?;
                if json_mode {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(
                            &json!({"settings": settings, "scheduler": scheduler})
                        )?
                    );
                } else {
                    print_value(&scheduler, 0);
                    print_value(&settings, 0);
                }
            }
        },
    }
    Ok(())
}

fn done(body: &Value, json_mode: bool, scope: &str) -> anyhow::Result<()> {
    if json_mode {
        println!("{}", serde_json::to_string_pretty(body)?);
        return Ok(());
    }
    let message = body["message"].as_str().unwrap_or_default();
    if body["success"] == json!(false) {
        anyhow::bail!("{message}");
    }
    println!("{scope}  {message}");
    Ok(())
}

async fn runtime_action(
    client: &Client,
    instance: &str,
    action: &str,
    json_mode: bool,
) -> anyhow::Result<()> {
    let body = client
        .post_scoped(
            &format!("/instances/{instance}/action"),
            instance,
            json!({"action": action}),
        )
        .await?;
    if json_mode {
        println!("{}", serde_json::to_string_pretty(&body)?);
        return Ok(());
    }
    let message = body["message"].as_str().unwrap_or_default();
    if body["success"] == json!(false) {
        anyhow::bail!("{message}");
    }
    println!("{message}");
    Ok(())
}

async fn instance_action(
    client: &Client,
    id: &str,
    action: &str,
    json_mode: bool,
) -> anyhow::Result<()> {
    let body = client
        .post(
            &format!("/instances/{id}/action"),
            json!({"action": action}),
        )
        .await?;
    if json_mode {
        println!("{}", serde_json::to_string_pretty(&body)?);
        return Ok(());
    }
    let message = body["message"].as_str().unwrap_or_default();
    if body["success"] == json!(false) {
        anyhow::bail!("{message}");
    }
    println!("{message}");
    Ok(())
}

struct Client {
    http: reqwest::Client,
    prefix: String,
    url: String,
    token: Option<String>,
}

impl Client {
    fn new(url: &str, token: Option<String>) -> anyhow::Result<Self> {
        let prefix = std::env::var("OP_API_PREFIX").unwrap_or_else(|_| API_PREFIX.to_owned());
        anyhow::ensure!(
            prefix.starts_with('/')
                && prefix[1..].split('/').all(|p| !matches!(p, "" | "." | "..")
                    && p.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))),
            "OP_API_PREFIX must be a path such as /api/v1"
        );
        Ok(Self {
            prefix,
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(120))
                .build()?,
            url: url.trim_end_matches('/').to_owned(),
            token,
        })
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}{}{path}", self.url, self.prefix)
    }

    fn auth(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(token) = &self.token {
            request.bearer_auth(token)
        } else {
            request
        }
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> anyhow::Result<Value> {
        let response = request
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("panel unreachable at {}: {e}", self.url))?;
        let status = response.status();
        let text = response.text().await?;
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::String(text.clone()));
        if !status.is_success() {
            let message = value["error"]["message"]
                .as_str()
                .or(value["detail"].as_str())
                .unwrap_or("request failed");
            anyhow::bail!("HTTP {status}: {message}");
        }
        if value["ok"] == json!(false) {
            let message = value["error"]["message"]
                .as_str()
                .or_else(|| value["output"].as_str())
                .or_else(|| value["message"].as_str())
                .unwrap_or("Panel reported failure");
            anyhow::bail!("{message}");
        }
        Ok(value)
    }

    async fn get(&self, path: &str) -> anyhow::Result<Value> {
        let request = self.auth(self.http.get(self.endpoint(path)));
        self.send(request).await
    }

    async fn get_scoped(&self, path: &str, instance: &str) -> anyhow::Result<Value> {
        let request = self
            .auth(self.http.get(self.endpoint(path)))
            .header("X-Instance", instance);
        self.send(request).await
    }

    async fn get_text_scoped(&self, path: &str, instance: &str) -> anyhow::Result<String> {
        let response = self
            .auth(self.http.get(self.endpoint(path)))
            .header("X-Instance", instance)
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("panel unreachable at {}: {e}", self.url))?;
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            anyhow::bail!("HTTP {status}: {text}");
        }
        Ok(text)
    }

    async fn post(&self, path: &str, body: Value) -> anyhow::Result<Value> {
        let request = self.auth(self.http.post(self.endpoint(path))).json(&body);
        self.send(request).await
    }

    async fn post_scoped(&self, path: &str, instance: &str, body: Value) -> anyhow::Result<Value> {
        let request = self
            .auth(self.http.post(self.endpoint(path)))
            .header("X-Instance", instance)
            .json(&body);
        self.send(request).await
    }

    async fn put_scoped(&self, path: &str, instance: &str, body: Value) -> anyhow::Result<Value> {
        let request = self
            .auth(self.http.put(self.endpoint(path)))
            .header("X-Instance", instance)
            .json(&body);
        self.send(request).await
    }

    async fn delete_scoped(&self, path: &str, instance: &str) -> anyhow::Result<Value> {
        let request = self
            .auth(self.http.delete(self.endpoint(path)))
            .header("X-Instance", instance);
        self.send(request).await
    }

    async fn post_multipart_scoped(
        &self,
        path: &str,
        instance: &str,
        form: reqwest::multipart::Form,
    ) -> anyhow::Result<Value> {
        let request = self
            .auth(self.http.post(self.endpoint(path)))
            .header("X-Instance", instance)
            .multipart(form);
        self.send(request).await
    }

    async fn delete(&self, path: &str) -> anyhow::Result<Value> {
        let request = self.auth(self.http.delete(self.endpoint(path)));
        self.send(request).await
    }
}

/// Aligned table with a dashed header separator, matching the panel's own
/// `?format=text` rendering.
fn print_table<const N: usize>(headers: &[&str; N], rows: &[[String; N]]) {
    let widths: Vec<usize> = (0..N)
        .map(|col| {
            rows.iter()
                .map(|row| row[col].chars().count())
                .chain(std::iter::once(headers[col].len()))
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |cells: &[String; N]| {
        cells
            .iter()
            .enumerate()
            .map(|(col, cell)| format!("{cell:<width$}", width = widths[col]))
            .collect::<Vec<_>>()
            .join("  ")
            .trim_end()
            .to_owned()
    };
    let header_cells: [String; N] = headers.map(str::to_owned);
    let header_line = line(&header_cells);
    println!("{header_line}");
    println!("{}", "-".repeat(header_line.chars().count()));
    for row in rows {
        println!("{}", line(row));
    }
}

/// Human rendering of an arbitrary JSON body: scalars as `key: value`,
/// containers pretty-printed beneath their key, indented by depth.
fn print_value(value: &Value, depth: usize) {
    let indent = "  ".repeat(depth);
    let Some(object) = value.as_object() else {
        println!("{indent}{value}");
        return;
    };
    for (key, val) in object {
        match val {
            Value::String(s) => println!("{indent}{key}: {s}"),
            Value::Number(_) | Value::Bool(_) | Value::Null => println!("{indent}{key}: {val}"),
            Value::Array(items) if items.iter().all(is_scalar) => {
                let rendered = items
                    .iter()
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                println!("{indent}{key}: [{rendered}]");
            }
            other => {
                println!("{indent}{key}:");
                print_value(other, depth + 1);
            }
        }
    }
}

fn is_scalar(value: &Value) -> bool {
    matches!(
        value,
        Value::String(_) | Value::Number(_) | Value::Bool(_) | Value::Null
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_flag_can_confirm_a_destructive_command() {
        let body = command_body(
            r#"{"command":"/delitems steam_1 Money","confirm":true}"#,
            false,
        )
        .unwrap();
        assert_eq!(body["confirm"], false);
        assert_eq!(
            command_body("give steam_1 Money", true).unwrap()["confirm"],
            true
        );
        assert!(command_body("{bad", false).is_err());
    }
}
