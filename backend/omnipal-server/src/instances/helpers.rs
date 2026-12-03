//! Instance id/slug rules and container naming.

/// Docker container name for one instance.
pub fn container_name(id: &str) -> String {
    format!("omnipal-{}", slug(id))
}

/// Docker-name-safe slug: lowercase alphanumeric plus `-`/`_`.
pub fn slug(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    let mut last_dash = true;
    for c in id.chars() {
        let emit = if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c.to_ascii_lowercase());
            true
        } else if !last_dash {
            out.push('-');
            true
        } else {
            false
        };
        last_dash = !emit;
    }
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() {
        "instance".into()
    } else {
        out.chars().take(48).collect()
    }
}

/// A valid instance id: what `slug` accepts plus readable boundaries.
pub fn valid_id(id: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        (1..=64).contains(&id.len()),
        "instance id must be 1..64 characters"
    );
    anyhow::ensure!(
        id.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')),
        "instance id may only contain letters, digits, '-' and '_'"
    );
    anyhow::ensure!(
        !id.starts_with('-') && !id.ends_with('-'),
        "instance id must not start or end with '-'"
    );
    Ok(())
}

/// Aggregate allocation vs capacity: returns a warning string when the
/// requested totals exceed what the host can realistically host.
pub fn overcommit_status(
    host_memory_mb: f64,
    reserve_mb: u64,
    allocated_memory_mb: u64,
    cpu_count: usize,
    allocated_cpus: f64,
) -> (Option<String>, Option<String>) {
    let budget = host_memory_mb - reserve_mb as f64;
    let memory = if allocated_memory_mb as f64 > budget && budget > 0.0 {
        Some(format!(
            "{} MiB allocated exceeds the host budget of {} MiB (total minus {} MiB panel reserve); \
             Palworld needs roughly 8-16 GiB per server — overcommitted instances will OOM",
            allocated_memory_mb, budget as u64, reserve_mb
        ))
    } else {
        None
    };
    let cpu = if allocated_cpus > cpu_count as f64 && cpu_count > 0 {
        Some(format!(
            "{allocated_cpus:.2} CPUs allocated exceeds the host's {cpu_count}; \
             container limits still enforce isolation, but expect contention"
        ))
    } else {
        None
    };
    (memory, cpu)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_container_safe() {
        assert_eq!(slug("Pal World"), "pal-world");
        assert_eq!(slug("pals_2"), "pals_2");
        assert_eq!(slug("--weird--"), "weird");
        assert_eq!(slug("!!!"), "instance");
        assert_eq!(container_name("Pal World"), "omnipal-pal-world");
    }

    #[test]
    fn ids_have_boundaries() {
        assert!(valid_id("pals").is_ok());
        assert!(valid_id("pals-2").is_ok());
        assert!(valid_id("").is_err());
        assert!(valid_id("-x").is_err());
        assert!(valid_id("x-").is_err());
        assert!(valid_id("a b").is_err());
        assert!(valid_id(&"x".repeat(65)).is_err());
    }

    #[test]
    fn overcommit_warns_beyond_capacity() {
        let (m, c) = overcommit_status(32768.0, 1024, 40960, 8, 9.0);
        assert!(m.is_some() && c.is_some());
        let (m, c) = overcommit_status(32768.0, 1024, 16384, 8, 6.0);
        assert!(m.is_none() && c.is_none());
        // Zero capacity never divides by zero.
        let _ = overcommit_status(0.0, 0, 1000, 0, 1.0);
    }
}
