//! Multi-instance management. Every instance is a psp-palworld-server
//! container; the panel creates its directories, builds the shared game
//! image when missing, and supervises the container.
//!
//! Submodules: [`types`] (persisted model), [`instance`] (service bundle),
//! [`manager`] (registry + lifecycle), [`builder`] (service construction),
//! [`capabilities`] (host probing), [`ports`] (port model + bind probes),
//! [`helpers`] (id/slug rules, container naming), [`consts`].

mod builder;
mod capabilities;
mod consts;
mod helpers;
mod instance;
mod manager;
mod ports;
mod types;

pub use capabilities::DeployCapabilities;
pub use consts::DEFAULT_INSTANCE;
pub use helpers::{container_name, overcommit_status, slug, valid_id};
pub use instance::Instance;
pub use manager::InstanceManager;
pub use ports::{ensure_instance_port, port_bindable, query_port_for, tcp_port_bindable};
pub use types::{
    AccessEntry, DockerConfig, InstanceRecord, PalworldInstanceConfig, ResourcePolicy, UserQuotas,
};
