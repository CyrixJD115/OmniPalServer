//! Multi-instance management. Every instance is a psp-palworld-server
//! container; the panel creates its directories, builds the shared game
//! image when missing, and supervises the container.
//!
//! Submodules: [`types`] (persisted model), [`instance`] (service bundle),
//! [`manager`] (registry + lifecycle), [`builder`] (service construction),
//! [`capabilities`] (host probing), [`ports`] (port model + bind probes),
//! [`hostports`] (what holds which host port, seen from the host),
//! [`helpers`] (id/slug rules, container naming), [`consts`].

mod builder;
mod capabilities;
mod helpers;
mod hostports;
mod instance;
mod manager;
mod ports;
mod types;

pub use capabilities::DeployCapabilities;
pub use helpers::{container_name, overcommit_status, slug, valid_id};
pub use hostports::{HostPorts, Wanted, container_tcp_listeners};
pub use instance::Instance;
pub use manager::InstanceManager;
pub use ports::{ensure_instance_port, port_bindable, query_port_for, tcp_port_bindable};
pub use types::{
    AccessEntry, DockerConfig, Exposure, HostPublish, InstanceRecord, MAX_EXTRA_PORTS,
    PalworldInstanceConfig, PortProto, PortPublish, ResourcePolicy, SERVICE_RCON, SERVICE_REST,
    ServicePort, UserQuotas, publishes_for,
};
