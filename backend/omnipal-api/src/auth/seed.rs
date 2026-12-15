//! Built-in role seeding: the stock role definitions, the permission lists
//! stock roles shipped before the unified role system, and the idempotent
//! seeding pass run when the auth store loads.

use std::collections::BTreeMap;

use super::consts::{PANEL_ONLY_PERMISSIONS, PERMISSIONS, PERMISSIONS_V2};
use super::types::{Role, timestamp};

/// One stock role definition: name, display, color, description, position,
/// permissions, default flag.
struct StockRole {
    name: &'static str,
    display: &'static str,
    color: &'static str,
    description: &'static str,
    position: i64,
    permissions: Vec<&'static str>,
    default: bool,
}

fn stock_roles() -> Vec<StockRole> {
    vec![
        StockRole {
            name: "owner",
            display: "Owner",
            color: "F0B232",
            description: "Full control of the panel, every instance, users, roles and quotas.",
            position: 100,
            permissions: PERMISSIONS.to_vec(),
            default: false,
        },
        StockRole {
            name: "admin",
            display: "Admin",
            color: "5865F2",
            description: "Manages every instance and can delegate access. CPU, memory and Docker limits stay with the owner.",
            position: 80,
            permissions: admin_permissions(),
            default: false,
        },
        StockRole {
            name: "moderator",
            display: "Moderator",
            color: "57F287",
            description: "Day-to-day operations: console, players, backups and file views.",
            position: 60,
            permissions: vec![
                "CONSOLE_VIEW",
                "CONSOLE_SEND",
                "SERVER_VIEW",
                "PLAYERS_VIEW",
                "PLAYERS_KICK",
                "PROPERTIES_VIEW",
                "MODS_VIEW",
                "BACKUPS_VIEW",
                "BACKUPS_CREATE",
                "BACKUPS_RESTORE",
                "BACKUPS_DELETE",
                "FILES_VIEW",
                "AUDIT_VIEW",
                "SETTINGS_VIEW",
            ],
            default: false,
        },
        StockRole {
            name: "instance-manager",
            display: "Instance Manager",
            color: "EB459E",
            description: "Runtime control of instances it is granted on — the classic 'manage' share.",
            position: 50,
            permissions: vec![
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
                "FILES_VIEW",
            ],
            default: false,
        },
        StockRole {
            name: "user",
            display: "User",
            color: "3498DB",
            description: "Creates and runs their own instances within their quotas.",
            position: 40,
            permissions: vec![
                "CONSOLE_VIEW",
                "CONSOLE_SEND",
                "SERVER_VIEW",
                "SERVER_MANAGE",
                "INSTANCES_CREATE",
                "PLAYERS_VIEW",
                "PLAYERS_KICK",
                "PROPERTIES_VIEW",
                "PROPERTIES_EDIT",
                "MODS_VIEW",
                "MODS_MANAGE",
                "BACKUPS_VIEW",
                "BACKUPS_CREATE",
                "BACKUPS_RESTORE",
                "FILES_VIEW",
                "FILES_WRITE",
            ],
            default: false,
        },
        StockRole {
            name: "viewer",
            display: "Viewer",
            color: "99AAB5",
            description: "Read-only: console, status and players. Default role for new users.",
            position: 20,
            permissions: vec!["CONSOLE_VIEW", "SERVER_VIEW", "PLAYERS_VIEW", "AUDIT_VIEW"],
            default: true,
        },
    ]
}

/// Admin's stock list: everything except panel-only infrastructure control
/// (CPU, memory, Docker), which stays with the owner unless granted on purpose.
fn admin_permissions() -> Vec<&'static str> {
    PERMISSIONS
        .iter()
        .copied()
        .filter(|p| !PANEL_ONLY_PERMISSIONS.contains(p))
        .collect()
}

/// Every permission list a stock role has shipped with in earlier versions.
/// Used to refresh stock roles on upgrade: if an existing role still has one
/// of these exact lists, it is brought up to the current stock list; once an
/// admin has customized a role, its permissions are never touched again.
fn legacy_stock_permissions(name: &str) -> Vec<Vec<&'static str>> {
    match name {
        "owner" | "admin" => vec![PERMISSIONS_V2.to_vec()],
        "moderator" => vec![vec![
            "CONSOLE_VIEW",
            "CONSOLE_SEND",
            "SERVER_VIEW",
            "PLAYERS_VIEW",
            "PLAYERS_KICK",
            "PROPERTIES_VIEW",
            "MODS_VIEW",
            "BACKUPS_VIEW",
            "BACKUPS_CREATE",
            "BACKUPS_RESTORE",
            "BACKUPS_DELETE",
            "FILES_VIEW",
            "AUDIT_VIEW",
            "SETTINGS_VIEW",
        ]],
        "user" => vec![vec![
            "CONSOLE_VIEW",
            "CONSOLE_SEND",
            "SERVER_VIEW",
            "SERVER_MANAGE",
            "INSTANCES_CREATE",
            "PLAYERS_VIEW",
            "PLAYERS_KICK",
            "PROPERTIES_VIEW",
            "PROPERTIES_EDIT",
            "MODS_VIEW",
            "MODS_MANAGE",
            "BACKUPS_VIEW",
            "BACKUPS_CREATE",
            "BACKUPS_RESTORE",
            "FILES_VIEW",
        ]],
        "viewer" => vec![vec![
            "CONSOLE_VIEW",
            "SERVER_VIEW",
            "PLAYERS_VIEW",
            "AUDIT_VIEW",
        ]],
        _ => vec![],
    }
}

/// Seed/refresh the built-in roles. Insertion-only for customized roles:
/// existing entries are untouched unless their permissions still match the
/// exact pre-unification stock list, in which case they gain the new stock
/// permissions (ROLES_MANAGE, INSTANCES_*) and presentation defaults.
pub(super) fn seed_roles(store: &mut BTreeMap<String, Role>) {
    for stock in stock_roles() {
        match store.entry(stock.name.to_string()) {
            std::collections::btree_map::Entry::Vacant(e) => {
                e.insert(Role {
                    name: stock.name.into(),
                    display_name: stock.display.into(),
                    description: stock.description.into(),
                    color: stock.color.into(),
                    permissions: stock.permissions.iter().map(|s| s.to_string()).collect(),
                    position: stock.position,
                    is_default: stock.default,
                    builtin: true,
                    grants_owner: stock.name == "owner",
                    created_at: timestamp(),
                });
            }
            std::collections::btree_map::Entry::Occupied(mut e) => {
                let role = e.get_mut();
                if role.name == "owner" {
                    // The owner sentinel always stays on the owner role.
                    role.grants_owner = true;
                }
                let current: Vec<&str> = role.permissions.iter().map(String::as_str).collect();
                if legacy_stock_permissions(stock.name).contains(&current) {
                    role.permissions = stock.permissions.iter().map(|s| s.to_string()).collect();
                }
                if role.color.is_empty() {
                    role.color = stock.color.into();
                }
                if role.description.is_empty()
                    || role.description
                        == "Manages every instance and can delegate access, within owner-set quotas."
                {
                    role.description = stock.description.into();
                }
                if role.position == 0 {
                    role.position = stock.position;
                }
                role.builtin = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role(name: &str, perms: &[&str]) -> Role {
        Role {
            name: name.into(),
            display_name: name.into(),
            description: String::new(),
            color: String::new(),
            permissions: perms.iter().map(|s| s.to_string()).collect(),
            position: 0,
            is_default: false,
            builtin: true,
            grants_owner: false,
            created_at: String::new(),
        }
    }

    #[test]
    fn stock_admin_cannot_change_resource_limits() {
        let mut store = BTreeMap::new();
        seed_roles(&mut store);
        let admin = &store["admin"];
        assert!(!admin.permissions.iter().any(|p| p == "INSTANCES_LIMITS"));
        assert!(admin.permissions.iter().any(|p| p == "INSTANCES_CONFIGURE"));
        assert!(store["owner"].grants_owner);
    }

    #[test]
    fn untouched_v2_admin_is_upgraded_but_custom_admin_is_kept() {
        let mut store = BTreeMap::new();
        store.insert("admin".into(), role("admin", PERMISSIONS_V2));
        seed_roles(&mut store);
        assert!(
            !store["admin"]
                .permissions
                .iter()
                .any(|p| p == "INSTANCES_LIMITS")
        );

        // A customized admin (the owner deliberately granted limits plus a
        // subset of the rest) is never rewritten.
        let mut store = BTreeMap::new();
        store.insert(
            "admin".into(),
            role("admin", &["SERVER_VIEW", "INSTANCES_LIMITS"]),
        );
        seed_roles(&mut store);
        assert_eq!(
            store["admin"].permissions,
            vec!["SERVER_VIEW".to_string(), "INSTANCES_LIMITS".to_string()]
        );
    }
}
