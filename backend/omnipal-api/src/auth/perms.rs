//! Permission resolution and enforcement on the `Auth` service: owner
//! detection, effective global permissions, per-instance permissions, the
//! `require`/`require_instance` gates, instance access checks and the `me`
//! projection.

use omnipal_core::error::{ApiError, Result};
use serde_json::{Value, json};

use super::Auth;
use super::consts::{INSTANCE_PERMISSIONS, PERMISSIONS};
use super::types::{User, is_owner_in_store, union_permissions};

impl Auth {
    /// True when any of the user's roles carries the owner sentinel. This —
    /// not a role *name* — is what owner checks test, so the Owner role can be
    /// renamed without breaking the platform.
    pub async fn is_owner(&self, user: &User) -> bool {
        let store = self.store.lock().await;
        is_owner_in_store(&store, user)
    }
    /// Effective global permissions: the union of every role the user holds.
    /// Owner-sentinel holders implicitly hold everything. Permissions are
    /// purely additive — no role combination can revoke, and security-critical
    /// rules (quotas, owner-only operations) are enforced outside this list.
    pub async fn permissions(&self, user: &User) -> Vec<String> {
        let store = self.store.lock().await;
        if is_owner_in_store(&store, user) {
            return PERMISSIONS.iter().map(|s| s.to_string()).collect();
        }
        union_permissions(&store, &user.roles)
    }
    /// Permissions a user holds on ONE instance.
    ///
    /// * The owner sentinel holds everything.
    /// * The instance's creator (`record.owner`) holds every
    ///   [`INSTANCE_PERMISSIONS`] entry — full control of the server itself,
    ///   but NOT panel-only infrastructure such as CPU/memory/Docker limits.
    /// * Holders of the global `INSTANCES_VIEW_ALL` capability (panel admins)
    ///   project their global permissions onto every instance.
    /// * An access entry grants the instance-scoped part of its roles only:
    ///   sharing a server with someone as "Owner" or "Admin" makes them a
    ///   co-operator of that server, never a panel administrator, so global
    ///   capabilities like `INSTANCES_LIMITS` or `USERS_*` cannot leak in.
    pub async fn instance_permissions(
        &self,
        user: &User,
        record: &omnipal_server::instances::InstanceRecord,
    ) -> Vec<String> {
        let store = self.store.lock().await;
        if is_owner_in_store(&store, user) {
            return PERMISSIONS.iter().map(|s| s.to_string()).collect();
        }
        let mut perms: Vec<String> = Vec::new();
        let global = union_permissions(&store, &user.roles);
        if global.iter().any(|p| p == "INSTANCES_VIEW_ALL") {
            perms.extend(global);
        }
        let mut add_instance_scoped = |granted: Vec<String>| {
            for p in granted {
                if INSTANCE_PERMISSIONS.contains(&p.as_str()) && !perms.contains(&p) {
                    perms.push(p);
                }
            }
        };
        if record.owner == user.username {
            add_instance_scoped(INSTANCE_PERMISSIONS.iter().map(|s| s.to_string()).collect());
        }
        if let Some(entry) = record.access.iter().find(|a| a.user == user.username) {
            add_instance_scoped(union_permissions(&store, entry.roles()));
        }
        perms
    }
    /// Panel-level infrastructure control: CPU and memory limits and the
    /// Docker options (image, bind IP, host mounts) of any instance. Only the
    /// owner sentinel or a GLOBAL `INSTANCES_LIMITS` grant qualifies —
    /// creating an instance or being shared on one never does.
    pub async fn can_manage_infrastructure(&self, user: &User) -> bool {
        let store = self.store.lock().await;
        is_owner_in_store(&store, user)
            || union_permissions(&store, &user.roles)
                .iter()
                .any(|p| p == "INSTANCES_LIMITS")
    }
    /// The permissions a role list would grant, as the role catalog stands.
    pub async fn role_permissions(&self, roles: &[String]) -> Vec<String> {
        let store = self.store.lock().await;
        union_permissions(&store, roles)
    }
    /// Whether every listed role exists in the catalog.
    pub async fn unknown_role<'a>(&self, roles: &'a [String]) -> Option<&'a str> {
        let store = self.store.lock().await;
        roles
            .iter()
            .find(|r| !store.roles.contains_key(r.as_str()))
            .map(String::as_str)
    }
    /// Whether a panel account with this name exists.
    pub async fn user_exists(&self, username: &str) -> bool {
        self.store.lock().await.users.contains_key(username)
    }
    pub async fn require(&self, user: &User, permission: &str) -> Result<()> {
        if !self.permissions(user).await.iter().any(|p| p == permission) {
            return Err(ApiError::forbidden(format!(
                "Missing permission: {permission}"
            )));
        }
        Ok(())
    }
    /// Instance-scoped permission gate: the union of global and
    /// access-entry role permissions, identical for every instance.
    pub async fn require_instance(
        &self,
        user: &User,
        permission: &str,
        record: &omnipal_server::instances::InstanceRecord,
    ) -> Result<()> {
        if !self
            .instance_permissions(user, record)
            .await
            .iter()
            .any(|p| p == permission)
        {
            return Err(ApiError::forbidden(format!(
                "Missing permission: {permission}"
            )));
        }
        Ok(())
    }
    /// Whether the user may see an instance at all: they own it, they hold
    /// the panel owner sentinel, they have an access entry on it, or they
    /// hold the global INSTANCES_VIEW_ALL capability.
    pub async fn can_access_instance(
        &self,
        user: &User,
        record: &omnipal_server::instances::InstanceRecord,
    ) -> bool {
        record.owner == user.username
            || record.access.iter().any(|a| a.user == user.username)
            || self.is_owner(user).await
            || self
                .permissions(user)
                .await
                .iter()
                .any(|p| p == "INSTANCES_VIEW_ALL")
    }
    pub async fn me(&self, user: &User) -> Value {
        let mut v = user.safe();
        v["key_scope"] = json!(user.key_scope);
        v["permissions"] = json!(self.permissions(user).await);
        // Owner status is a sentinel on a role, not a role name: the UI must
        // not guess it from `role == "owner"` (the role can be renamed).
        v["is_owner"] = json!(self.is_owner(user).await);
        // Authenticated-only: the seeded default password being active is a
        // first-run state the panel should warn about, but it must not be
        // public pre-login (it would confirm the default pair works).
        v["default_credentials"] = json!(self.default_credentials_active());
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omnipal_server::instances::{AccessEntry, InstanceRecord};
    use serde_json::json;
    use std::sync::Arc;

    async fn auth() -> (Auth, User, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let config = omnipal_core::config::Config::for_root(dir.path());
        tokio::fs::create_dir_all(&config.data_dir).await.unwrap();
        tokio::fs::create_dir_all(&config.logs_dir).await.unwrap();
        let auth = Auth::new(Arc::new(config)).await.unwrap();
        let owner = auth
            .store
            .lock()
            .await
            .users
            .values()
            .next()
            .cloned()
            .unwrap();
        assert!(
            auth.is_owner(&owner).await,
            "bootstrap account is the owner"
        );
        (auth, owner, dir)
    }

    #[tokio::test]
    async fn never_silently_widen_a_key_or_discard_an_expiry() {
        let (auth, owner, _dir) = auth().await;
        for invalid in [
            json!({"name":"test","scope":false}),
            json!({"name":"test","expires_days":-1}),
            json!({"name":"test","expires_days":"30"}),
        ] {
            assert!(auth.create_api_key(&owner, &invalid).await.is_err());
        }
        let key = auth
            .create_api_key(
                &owner,
                &json!({"name":"test","scope":"read_only","expires_days":1}),
            )
            .await
            .unwrap();
        let actor = auth
            .resolve_api_key(None, key["key"].as_str().unwrap(), "local")
            .await
            .unwrap();
        assert_eq!(auth.me(&actor).await["key_scope"], "read_only");
        assert!(auth.list_api_keys(&actor, false).await.is_err());
        assert!(auth.me(&owner).await["key_scope"].is_null());
    }

    async fn add_user(auth: &Auth, owner: &User, name: &str, roles: &[&str]) -> User {
        auth.mutate_user(
            owner,
            name,
            Some(json!({"username": name, "password": "secret-pass", "roles": roles})),
            true,
        )
        .await
        .unwrap();
        auth.store.lock().await.users[name].clone()
    }

    fn record(owner: &str, access: Vec<AccessEntry>) -> InstanceRecord {
        serde_yaml::from_str::<InstanceRecord>(&format!(
            "id: pals\nname: Pals\nowner: {owner}\ncreated_at: ''\n"
        ))
        .map(|mut r| {
            r.access = access;
            r
        })
        .unwrap()
    }

    /// The reported bug: a plain "user" account shared on an instance as
    /// Owner, Admin or Moderator could change its CPU cores and memory.
    #[tokio::test]
    async fn shared_roles_never_grant_resource_limits() {
        let (auth, owner, _dir) = auth().await;
        let friend = add_user(&auth, &owner, "friend", &["user"]).await;
        for role in ["owner", "admin", "moderator", "instance-manager"] {
            let rec = record(
                &owner.username,
                vec![AccessEntry {
                    user: "friend".into(),
                    roles: vec![role.into()],
                    level: None,
                }],
            );
            let perms = auth.instance_permissions(&friend, &rec).await;
            assert!(
                !perms.iter().any(|p| p == "INSTANCES_LIMITS"),
                "shared as {role} must not grant INSTANCES_LIMITS"
            );
            assert!(
                perms
                    .iter()
                    .all(|p| INSTANCE_PERMISSIONS.contains(&p.as_str())),
                "shared as {role} leaked a panel-level permission: {perms:?}"
            );
        }
        assert!(!auth.can_manage_infrastructure(&friend).await);
        // Shared as the Owner ROLE does not make them a panel owner either.
        assert!(!auth.is_owner(&friend).await);
    }

    #[tokio::test]
    async fn creators_run_their_server_but_not_its_limits() {
        let (auth, owner, _dir) = auth().await;
        let creator = add_user(&auth, &owner, "creator", &["user"]).await;
        let rec = record("creator", vec![]);
        let perms = auth.instance_permissions(&creator, &rec).await;
        for p in [
            "SERVER_MANAGE",
            "INSTANCES_CONFIGURE",
            "INSTANCES_SHARE",
            "FILES_WRITE",
        ] {
            assert!(perms.iter().any(|x| x == p), "creator should hold {p}");
        }
        assert!(!perms.iter().any(|p| p == "INSTANCES_LIMITS"));
        assert!(!auth.can_manage_infrastructure(&creator).await);
    }

    #[tokio::test]
    async fn only_owner_or_global_grant_manages_infrastructure() {
        let (auth, owner, _dir) = auth().await;
        assert!(auth.can_manage_infrastructure(&owner).await);
        let admin = add_user(&auth, &owner, "admin1", &["admin"]).await;
        assert!(
            !auth.can_manage_infrastructure(&admin).await,
            "stock Admin no longer changes CPU/memory/Docker"
        );
        // The owner can still delegate it on purpose with a custom role.
        auth.mutate_role(
            &owner,
            "infra",
            Some(json!({"permissions": ["INSTANCES_LIMITS"]})),
            true,
        )
        .await
        .unwrap();
        let ops = add_user(&auth, &owner, "ops", &["infra"]).await;
        assert!(auth.can_manage_infrastructure(&ops).await);
    }

    #[tokio::test]
    async fn user_editors_cannot_take_over_stronger_accounts() {
        let (auth, owner, _dir) = auth().await;
        auth.mutate_role(
            &owner,
            "helpdesk",
            Some(json!({"permissions": ["USERS_VIEW", "USERS_EDIT", "USERS_DELETE", "CONSOLE_VIEW"]})),
            true,
        )
        .await
        .unwrap();
        let helpdesk = add_user(&auth, &owner, "helpdesk1", &["helpdesk"]).await;
        add_user(&auth, &owner, "admin1", &["admin"]).await;
        let reset = auth
            .mutate_user(
                &helpdesk,
                "admin1",
                Some(json!({"password": "hijacked1"})),
                false,
            )
            .await;
        assert!(
            reset.is_err(),
            "password reset of a stronger account must fail"
        );
        assert!(
            auth.mutate_user(&helpdesk, "admin1", None, false)
                .await
                .is_err()
        );
        // Weaker accounts remain manageable.
        add_user(&auth, &owner, "watcher", &["viewer"]).await;
        let weaker = auth
            .mutate_user(
                &helpdesk,
                "watcher",
                Some(json!({"display_name": "W"})),
                false,
            )
            .await;
        assert!(
            weaker.is_err(),
            "viewer holds SERVER_VIEW, which helpdesk lacks"
        );
        auth.mutate_role(&owner, "helpdesk", Some(json!({"permissions": ["USERS_VIEW", "USERS_EDIT", "CONSOLE_VIEW", "SERVER_VIEW", "PLAYERS_VIEW", "AUDIT_VIEW"]})), false)
            .await
            .unwrap();
        let helpdesk = auth.store.lock().await.users["helpdesk1"].clone();
        assert!(
            auth.mutate_user(
                &helpdesk,
                "watcher",
                Some(json!({"display_name": "W"})),
                false
            )
            .await
            .is_ok()
        );
    }
}
