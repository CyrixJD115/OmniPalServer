//! The permission catalog shared by permission resolution, role seeding and
//! role administration, plus the panel settings file name used by the auth
//! service.

pub const PERMISSIONS: &[&str] = &[
    "CONSOLE_VIEW",
    "CONSOLE_SEND",
    "SERVER_VIEW",
    "SERVER_MANAGE",
    "PLAYERS_VIEW",
    "PLAYERS_KICK",
    "PLAYERS_BAN",
    "PROPERTIES_VIEW",
    "PROPERTIES_EDIT",
    "MODS_VIEW",
    "MODS_MANAGE",
    "BACKUPS_VIEW",
    "BACKUPS_CREATE",
    "BACKUPS_RESTORE",
    "BACKUPS_DELETE",
    "USERS_VIEW",
    "USERS_CREATE",
    "USERS_EDIT",
    "USERS_DELETE",
    "ROLES_MANAGE",
    "FILES_VIEW",
    "FILES_WRITE",
    "AUDIT_VIEW",
    "SETTINGS_VIEW",
    "SETTINGS_EDIT",
    "INSTANCES_CREATE",
    "INSTANCES_VIEW_ALL",
    "INSTANCES_SHARE",
    "INSTANCES_DELETE",
    "INSTANCES_LIMITS",
    "INSTANCES_CONFIGURE",
];
/// Permissions that only make sense on one instance; they are the set instance
/// access roles may grant (global-only capabilities like USERS_* or
/// INSTANCES_CREATE are never implied by instance access).
///
/// `INSTANCES_LIMITS` is deliberately NOT here: CPU, memory and Docker
/// options are host-level infrastructure decided by the panel owner (or a
/// holder of the GLOBAL `INSTANCES_LIMITS` grant), never by an instance's
/// creator or by anyone it is shared with. `INSTANCES_CONFIGURE` covers the
/// instance's own settings (name, ports, launch options, backup schedule).
pub const INSTANCE_PERMISSIONS: &[&str] = &[
    "CONSOLE_VIEW",
    "CONSOLE_SEND",
    "SERVER_VIEW",
    "SERVER_MANAGE",
    "PLAYERS_VIEW",
    "PLAYERS_KICK",
    "PLAYERS_BAN",
    "PROPERTIES_VIEW",
    "PROPERTIES_EDIT",
    "MODS_VIEW",
    "MODS_MANAGE",
    "BACKUPS_VIEW",
    "BACKUPS_CREATE",
    "BACKUPS_RESTORE",
    "BACKUPS_DELETE",
    "FILES_VIEW",
    "FILES_WRITE",
    "INSTANCES_SHARE",
    "INSTANCES_DELETE",
    "INSTANCES_CONFIGURE",
];

/// Panel-level capabilities that instance ownership or instance access can
/// never confer; only the owner sentinel or a global role grants them.
pub const PANEL_ONLY_PERMISSIONS: &[&str] = &["INSTANCES_LIMITS"];

/// The full catalog as it shipped before `INSTANCES_CONFIGURE` existed. Stock
/// roles still carrying exactly this list are refreshed on upgrade.
pub(super) const PERMISSIONS_V2: &[&str] = &[
    "CONSOLE_VIEW",
    "CONSOLE_SEND",
    "SERVER_VIEW",
    "SERVER_MANAGE",
    "PLAYERS_VIEW",
    "PLAYERS_KICK",
    "PLAYERS_BAN",
    "PROPERTIES_VIEW",
    "PROPERTIES_EDIT",
    "MODS_VIEW",
    "MODS_MANAGE",
    "BACKUPS_VIEW",
    "BACKUPS_CREATE",
    "BACKUPS_RESTORE",
    "BACKUPS_DELETE",
    "USERS_VIEW",
    "USERS_CREATE",
    "USERS_EDIT",
    "USERS_DELETE",
    "ROLES_MANAGE",
    "FILES_VIEW",
    "FILES_WRITE",
    "AUDIT_VIEW",
    "SETTINGS_VIEW",
    "SETTINGS_EDIT",
    "INSTANCES_CREATE",
    "INSTANCES_VIEW_ALL",
    "INSTANCES_SHARE",
    "INSTANCES_DELETE",
    "INSTANCES_LIMITS",
];

pub(super) const DEFAULT_PANEL_SETTINGS: &str = "panel_settings.yaml";
