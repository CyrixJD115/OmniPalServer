//! `Engine.ini` — the performance/netcode tuning file the game container
//! would otherwise generate from environment variables
//! (`DISABLE_GENERATE_ENGINE=true`: the panel owns the file instead).
//! Sections, keys, and defaults follow psp-palworld-server's
//! `Engine.ini.template` exactly; anything else in the file is preserved.

use super::ueini::Ini;
use anyhow::Context as _;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub struct Def {
    pub section: &'static str,
    pub key: &'static str,
    pub kind: ValueKind,
    pub default: &'static str,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub description: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    Bool,
    Int,
    Float,
    Raw,
}

pub static DEFS: &[Def] = &[
    Def {
        section: "/script/onlinesubsystemutils.ipnetdriver",
        key: "LanServerMaxTickRate",
        kind: ValueKind::Int,
        default: "120",
        min: Some(10.0),
        max: Some(240.0),
        description: "Tick rate cap on LAN servers.",
    },
    Def {
        section: "/script/onlinesubsystemutils.ipnetdriver",
        key: "NetServerMaxTickRate",
        kind: ValueKind::Int,
        default: "120",
        min: Some(10.0),
        max: Some(240.0),
        description: "Tick rate cap on internet servers (30 is the classic smooth setting; 120 costs a lot of CPU).",
    },
    Def {
        section: "/script/engine.player",
        key: "ConfiguredInternetSpeed",
        kind: ValueKind::Int,
        default: "104857600",
        min: Some(1024.0),
        max: Some(1073741824.0),
        description: "Per-client internet bandwidth in bytes/second.",
    },
    Def {
        section: "/script/engine.player",
        key: "ConfiguredLanSpeed",
        kind: ValueKind::Int,
        default: "104857600",
        min: Some(1024.0),
        max: Some(1073741824.0),
        description: "Per-client LAN bandwidth in bytes/second.",
    },
    Def {
        section: "/script/socketsubsystemepic.epicnetdriver",
        key: "MaxClientRate",
        kind: ValueKind::Int,
        default: "104857600",
        min: Some(1024.0),
        max: Some(1073741824.0),
        description: "Per-client cap on the Epic Online Services net driver.",
    },
    Def {
        section: "/script/socketsubsystemepic.epicnetdriver",
        key: "MaxInternetClientRate",
        kind: ValueKind::Int,
        default: "104857600",
        min: Some(1024.0),
        max: Some(1073741824.0),
        description: "Per-client internet cap on the Epic net driver.",
    },
    Def {
        section: "/script/engine.engine",
        key: "bSmoothFrameRate",
        kind: ValueKind::Bool,
        default: "true",
        min: None,
        max: None,
        description: "Smooth the server frame rate between the bounds below.",
    },
    Def {
        section: "/script/engine.engine",
        key: "SmoothedFrameRateRange",
        kind: ValueKind::Raw,
        default: "(LowerBound=(Type=Inclusive,Value=30.000000),UpperBound=(Type=Exclusive,Value=120.000000))",
        min: None,
        max: None,
        description: "Smoothing bounds tuple (advanced).",
    },
    Def {
        section: "/script/engine.engine",
        key: "bUseFixedFrameRate",
        kind: ValueKind::Bool,
        default: "false",
        min: None,
        max: None,
        description: "Pin the frame rate exactly (expensive).",
    },
    Def {
        section: "/script/engine.engine",
        key: "FixedFrameRate",
        kind: ValueKind::Int,
        default: "120",
        min: Some(1.0),
        max: Some(240.0),
        description: "Fixed frame rate value when bUseFixedFrameRate is on.",
    },
    Def {
        section: "/script/engine.engine",
        key: "MinDesiredFrameRate",
        kind: ValueKind::Int,
        default: "60",
        min: Some(1.0),
        max: Some(240.0),
        description: "Minimum frame rate the engine tries to keep.",
    },
    Def {
        section: "/script/engine.engine",
        key: "NetClientTicksPerSecond",
        kind: ValueKind::Int,
        default: "120",
        min: Some(1.0),
        max: Some(240.0),
        description: "Client network updates per second.",
    },
];

fn def(section: &str, key: &str) -> Option<&'static Def> {
    let s = section.to_ascii_lowercase();
    DEFS.iter()
        .find(|d| d.section == s && d.key.eq_ignore_ascii_case(key))
}

/// A parsed `Engine.ini` document.
#[derive(Clone, Debug, Default)]
pub struct EngineIni {
    pub ini: Ini,
}

impl EngineIni {
    pub fn parse(text: &str) -> Self {
        Self {
            ini: Ini::parse(text),
        }
    }

    /// The document psp-palworld-server generates from its defaults.
    pub fn defaults() -> Self {
        let mut ini = Ini::default();
        for d in DEFS {
            ini.set(d.section, d.key, d.default);
        }
        Self { ini }
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.ini.get(section, key)
    }

    /// Validate and set a known key. Unknown keys are written verbatim.
    pub fn set(&mut self, section: &str, key: &str, value: &Value) -> anyhow::Result<()> {
        let raw = Self::encode(section, key, value)?;
        self.ini.set(section, key, &raw);
        Ok(())
    }

    /// Validate and replace one line of a repeated key (`Paths=` in
    /// `[Core.System]`), addressed by the `index` that `describe` reports.
    pub fn set_nth(
        &mut self,
        section: &str,
        key: &str,
        index: usize,
        value: &Value,
    ) -> anyhow::Result<()> {
        let raw = Self::encode(section, key, value)?;
        anyhow::ensure!(
            self.ini.set_nth(section, key, index, &raw),
            "{key} line {} is no longer in [{section}]; refresh and try again",
            index + 1
        );
        Ok(())
    }

    /// The validated text of `value` for this key.
    fn encode(section: &str, key: &str, value: &Value) -> anyhow::Result<String> {
        let known = def(section, key).copied();
        let raw = match known {
            Some(Def {
                kind: ValueKind::Bool,
                ..
            }) => {
                let v = value.as_bool().context("'value' must be a boolean")?;
                if v { "true".into() } else { "false".into() }
            }
            Some(Def {
                kind: ValueKind::Int,
                min,
                max,
                ..
            }) => {
                let v = value
                    .as_i64()
                    .or_else(|| value.as_str()?.parse().ok())
                    .context("'value' must be an integer")?;
                if let Some(min) = min {
                    anyhow::ensure!((v as f64) >= min, "{key} must be at least {min}");
                }
                if let Some(max) = max {
                    anyhow::ensure!((v as f64) <= max, "{key} must be at most {max}");
                }
                v.to_string()
            }
            Some(Def {
                kind: ValueKind::Float,
                min,
                max,
                ..
            }) => {
                let v = value
                    .as_f64()
                    .or_else(|| value.as_str()?.parse().ok())
                    .context("'value' must be a number")?;
                if let Some(min) = min {
                    anyhow::ensure!(v >= min, "{key} must be at least {min}");
                }
                if let Some(max) = max {
                    anyhow::ensure!(v <= max, "{key} must be at most {max}");
                }
                format!("{v:.6}")
            }
            _ => {
                let s = value
                    .as_str()
                    .context("'value' must be a string")?
                    .trim()
                    .to_owned();
                anyhow::ensure!(
                    !s.contains(['\n', '\r', '\0']),
                    "value must be a single line"
                );
                s
            }
        };
        Ok(raw)
    }

    /// Rendered document. The UE content Paths block ([Core.System]) is
    /// appended whenever missing: the game resolves its content packs through
    /// it, psp's template relies on the game writing it at boot, and that
    /// never happens with DISABLE_GENERATE_ENGINE=true (the panel owns the
    /// file).
    pub fn to_text(&self) -> String {
        let mut text = self.ini.to_text();
        if !text.to_ascii_lowercase().contains("[core.system]") {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(
                "\n[Core.System]\nPaths=../../../Engine/Content\nPaths=../../../Pal/Content\n",
            );
        }
        text
    }

    /// Typed view of every known key plus raw passthrough of the rest.
    pub fn describe(&self) -> Value {
        let mut items = Vec::new();
        for d in DEFS {
            let raw = self.get(d.section, d.key).unwrap_or(d.default).to_owned();
            let value = match d.kind {
                ValueKind::Bool => json!(raw.eq_ignore_ascii_case("true")),
                ValueKind::Int => json!(raw.parse::<i64>().unwrap_or(0)),
                ValueKind::Float => json!(raw.parse::<f64>().unwrap_or(0.0)),
                ValueKind::Raw => json!(raw),
            };
            items.push(json!({
                "section": d.section,
                "key": d.key,
                "index": null,
                "kind": d.kind,
                "value": value,
                "raw": raw,
                "default": d.default,
                "min": d.min,
                "max": d.max,
                "description": d.description,
            }));
        }
        // Keys the template does not know stay visible and editable raw. One
        // key may repeat (UE arrays), so each line also carries its position
        // among its namesakes: section + key alone does not identify it.
        let mut seen: HashMap<(String, String), usize> = HashMap::new();
        for (section, pairs) in self
            .ini
            .sections
            .iter()
            .filter(|s| !s.header.is_empty())
            .map(|s| (s.header.clone(), s.lines.clone()))
        {
            for line in pairs {
                if let super::ueini::Line::Kv { key, value } = line {
                    let known = def(&section, &key).is_some();
                    if !known {
                        let count = seen
                            .entry((section.clone(), key.to_ascii_lowercase()))
                            .or_default();
                        let index = *count;
                        *count += 1;
                        items.push(json!({
                            "section": section,
                            "key": key,
                            "index": index,
                            "kind": "raw",
                            "value": value,
                            "raw": value,
                            "default": null,
                            "min": null,
                            "max": null,
                            "description": "Preserved from the file.",
                        }));
                    }
                }
            }
        }
        json!(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The default file holds `Paths=` twice. The editor once keyed its rows
    /// by section + key alone and failed to open on exactly this file.
    #[test]
    fn repeated_keys_are_listed_and_edited_separately() {
        let mut e = EngineIni::parse(&EngineIni::defaults().to_text());
        let items = e.describe();
        let items = items.as_array().unwrap();
        let ids: std::collections::HashSet<_> = items
            .iter()
            .map(|i| format!("{}/{}/{}", i["section"], i["key"], i["index"]))
            .collect();
        assert_eq!(ids.len(), items.len(), "every entry is addressable");
        let paths: Vec<_> = items.iter().filter(|i| i["key"] == "Paths").collect();
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[1]["index"], 1);

        e.set_nth("core.system", "Paths", 1, &json!("../../../Pal/Other"))
            .unwrap();
        assert!(
            e.to_text().contains(
                "[Core.System]\nPaths=../../../Engine/Content\nPaths=../../../Pal/Other\n"
            )
        );
        assert!(
            e.set_nth("core.system", "Paths", 2, &json!("x")).is_err(),
            "a line that is gone is refused, not appended"
        );
        assert!(
            e.set_nth("core.system", "Paths", 0, &json!("a\nb"))
                .is_err()
        );
    }

    #[test]
    fn defaults_carry_the_content_paths_block() {
        let text = EngineIni::defaults().to_text();
        assert!(text.to_ascii_lowercase().contains("[core.system]"));
        assert!(text.contains("Paths=../../../Engine/Content"));
        assert!(text.contains("Paths=../../../Pal/Content"));
        // Parsing an existing document with the block must not duplicate it.
        let round = EngineIni::parse(&text).to_text();
        assert_eq!(
            round.matches("[Core.System]").count() + round.matches("[core.system]").count(),
            1
        );
    }

    #[test]
    fn defaults_render_like_the_psp_template() {
        let text = EngineIni::defaults().to_text();
        assert!(text.contains("[/script/onlinesubsystemutils.ipnetdriver]"));
        assert!(text.contains("LanServerMaxTickRate=120"));
        assert!(text.contains("NetServerMaxTickRate=120"));
        assert!(text.contains("[/script/socketsubsystemepic.epicnetdriver]"));
        assert!(text.contains("MaxInternetClientRate=104857600"));
        assert!(text.contains("SmoothedFrameRateRange=(LowerBound=(Type=Inclusive,Value=30.000000),UpperBound=(Type=Exclusive,Value=120.000000))"));
        // Sections appear once, in template order.
        assert!(
            text.find("[/script/onlinesubsystemutils.ipnetdriver]")
                .unwrap()
                < text.find("[/script/engine.player]").unwrap()
        );
    }

    #[test]
    fn set_validates_and_preserves_unknown_keys() {
        let mut e = EngineIni::defaults();
        e.set(
            "/script/onlinesubsystemutils.ipnetdriver",
            "NetServerMaxTickRate",
            &json!(30),
        )
        .unwrap();
        assert_eq!(
            e.get(
                "/script/onlinesubsystemutils.ipnetdriver",
                "NetServerMaxTickRate"
            ),
            Some("30")
        );
        assert!(
            e.set(
                "/script/onlinesubsystemutils.ipnetdriver",
                "NetServerMaxTickRate",
                &json!(9)
            )
            .is_err()
        );
        e.set("/script/engine.engine", "bSmoothFrameRate", &json!(false))
            .unwrap();
        assert_eq!(
            e.get("/script/engine.engine", "bSmoothFrameRate"),
            Some("false")
        );
        // Unknown keys pass through verbatim.
        e.set("/custom/section", "MyKey", &json!("(A=1,B=2)"))
            .unwrap();
        assert_eq!(e.get("/custom/section", "MyKey"), Some("(A=1,B=2)"));
        let round = EngineIni::parse(&e.to_text());
        assert_eq!(round.to_text(), e.to_text(), "round trip is stable");
    }
}
