//! Minimal Unreal Engine `.ini` value syntax: `Section=(Key=Value,...)`
//! tuples with quoted strings, nested tuples, and bare scalars. Shared by the
//! `PalWorldSettings.ini` and `Engine.ini` editors so neither ever splits on
//! a comma inside a quoted string or a nested `(…)`.

use std::fmt;

/// One `Key=Value` pair inside a tuple, with the value kept exactly as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    pub raw: String,
}

/// Split the inside of a tuple (`a=1, b="x, y", c=(1,2)`) into entries.
/// Depth tracks parentheses so nested tuples stay whole; quotes protect
/// commas and parentheses inside strings. Malformed parts are kept as
/// key-only entries rather than dropped, so a round-trip never loses data.
pub fn parse_tuple(body: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let mut in_string = false;
    for ch in body.chars() {
        match ch {
            '"' => {
                in_string = !in_string;
                current.push(ch);
            }
            '(' if !in_string => {
                depth += 1;
                current.push(ch);
            }
            ')' if !in_string => {
                depth = depth.saturating_sub(1);
                current.push(ch);
            }
            ',' if !in_string && depth == 0 => {
                push_entry(&mut out, &current);
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    push_entry(&mut out, &current);
    out
}

fn push_entry(out: &mut Vec<Entry>, part: &str) {
    let part = part.trim();
    if part.is_empty() {
        return;
    }
    match part.split_once('=') {
        Some((k, v)) => out.push(Entry {
            key: k.trim().to_owned(),
            raw: v.trim().to_owned(),
        }),
        None => out.push(Entry {
            key: part.to_owned(),
            raw: String::new(),
        }),
    }
}

/// Render entries back to tuple syntax (no outer parentheses).
pub fn format_tuple(entries: &[Entry]) -> String {
    entries
        .iter()
        .map(|e| {
            if e.raw.is_empty() {
                e.key.clone()
            } else {
                format!("{}={}", e.key, e.raw)
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// The scalar kind of a raw value, as written in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    Str,
    Bool,
    Int,
    Float,
    List,
    Tuple,
    Empty,
}

pub fn scalar_kind(raw: &str) -> Scalar {
    let t = raw.trim();
    if t.is_empty() {
        Scalar::Empty
    } else if t.starts_with('"') && t.ends_with('"') && t.len() >= 2 {
        Scalar::Str
    } else if t.starts_with('(') && t.ends_with(')') {
        // `(Steam,Xbox)` is a list; `(LowerBound=(…),UpperBound=(…))` a tuple.
        if t[1..t.len() - 1].contains('=') {
            Scalar::Tuple
        } else {
            Scalar::List
        }
    } else if t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("false") {
        Scalar::Bool
    } else if t.parse::<i64>().is_ok() {
        Scalar::Int
    } else if t.parse::<f64>().is_ok() {
        Scalar::Float
    } else {
        Scalar::Str
    }
}

/// Unquote a string scalar (`"abc"` → `abc`). A bare token is returned as is.
pub fn unquote(raw: &str) -> String {
    let t = raw.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        t[1..t.len() - 1].to_owned()
    } else {
        t.to_owned()
    }
}

/// Quote a string for an ini value. Double quotes and newlines are not
/// representable in UE ini strings and are stripped rather than escaped.
pub fn quote(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .filter(|c| *c != '"' && *c != '\n' && *c != '\r')
        .collect();
    format!("\"{cleaned}\"")
}

/// Parse a list value `(Steam,Xbox,PS5,Mac)` or `("PALBOX", "RepairBench")`
/// into its items (unquoted).
pub fn parse_list(raw: &str) -> Vec<String> {
    let t = raw.trim();
    let inner = t
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(t);
    parse_tuple(inner)
        .into_iter()
        .filter(|e| e.raw.is_empty())
        .map(|e| unquote(&e.key))
        .collect()
}

/// Render items as a bare list tuple, the form Palworld writes for
/// `CrossplayPlatforms`.
pub fn format_list(items: &[String]) -> String {
    format!(
        "({})",
        items
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(",")
    )
}

/// A parsed `.ini` document: ordered sections with ordered key/value lines.
/// Comments (`;` at line start) and blank lines are preserved verbatim.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ini {
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// Lower-cased `[header]` without brackets, e.g. `/script/engine.engine`.
    pub header: String,
    /// Exactly how the header was written in the file.
    pub header_raw: String,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Blank,
    Comment(String),
    /// `Key=Value` with both halves kept verbatim.
    Kv {
        key: String,
        value: String,
    },
}

impl Ini {
    pub fn parse(text: &str) -> Self {
        let mut ini = Ini::default();
        // Lines before the first header go into a pseudo section.
        let mut current = Section {
            header: String::new(),
            header_raw: String::new(),
            lines: Vec::new(),
        };
        for raw in text.lines() {
            let line = raw.trim_end_matches('\r');
            let t = line.trim();
            if t.starts_with('[') && t.ends_with(']') {
                ini.sections.push(current);
                current = Section {
                    header: t[1..t.len() - 1].trim().to_ascii_lowercase(),
                    header_raw: t.to_owned(),
                    lines: Vec::new(),
                };
            } else if t.is_empty() {
                current.lines.push(Line::Blank);
            } else if t.starts_with(';') || t.starts_with('#') {
                current.lines.push(Line::Comment(line.to_owned()));
            } else if let Some((k, v)) = line.split_once('=') {
                current.lines.push(Line::Kv {
                    key: k.trim().to_owned(),
                    value: v.trim().to_owned(),
                });
            } else {
                current.lines.push(Line::Comment(line.to_owned()));
            }
        }
        ini.sections.push(current);
        ini
    }

    pub fn section(&self, header: &str) -> Option<&Section> {
        let h = header.trim().to_ascii_lowercase();
        self.sections.iter().find(|s| s.header == h)
    }

    pub fn section_mut(&mut self, header: &str) -> Option<&mut Section> {
        let h = header.trim().to_ascii_lowercase();
        self.sections.iter_mut().find(|s| s.header == h)
    }

    /// Append a section if it does not exist; returns the mutable section.
    pub fn section_or_add(&mut self, header: &str) -> &mut Section {
        let h = header.trim().to_ascii_lowercase();
        if let Some(i) = self.sections.iter().position(|s| s.header == h) {
            return &mut self.sections[i];
        }
        self.sections.push(Section {
            header: h,
            header_raw: format!("[{}]", header.trim()),
            lines: Vec::new(),
        });
        self.sections.last_mut().expect("just pushed")
    }

    /// Every `Key=Value` of a section in file order (keys lower-cased for
    /// lookup; UE ini keys are case-insensitive).
    pub fn pairs(&self, header: &str) -> Vec<(String, String)> {
        self.section(header)
            .map(|s| {
                s.lines
                    .iter()
                    .filter_map(|l| match l {
                        Line::Kv { key, value } => Some((key.clone(), value.clone())),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn get(&self, header: &str, key: &str) -> Option<&str> {
        let k = key.to_ascii_lowercase();
        self.section(header).and_then(|s| {
            s.lines.iter().find_map(|l| match l {
                Line::Kv { key, value } if key.to_ascii_lowercase() == k => Some(value.as_str()),
                _ => None,
            })
        })
    }

    /// Set (or append) `key` in `section`, preserving the position of an
    /// existing key.
    pub fn set(&mut self, header: &str, key: &str, value: &str) {
        let k = key.to_ascii_lowercase();
        let section = self.section_or_add(header);
        for line in section.lines.iter_mut() {
            if let Line::Kv {
                key: existing,
                value: v,
            } = line
                && existing.to_ascii_lowercase() == k
            {
                *v = value.to_owned();
                return;
            }
        }
        section.lines.push(Line::Kv {
            key: key.to_owned(),
            value: value.to_owned(),
        });
    }

    /// Replace the value of the `index`-th `key` line (0-based, file order,
    /// across every section with this header). UE arrays repeat one key per
    /// element, so [`Ini::set`] can only ever reach the first. False when
    /// there is no such line.
    pub fn set_nth(&mut self, header: &str, key: &str, index: usize, value: &str) -> bool {
        let h = header.trim().to_ascii_lowercase();
        let line = self
            .sections
            .iter_mut()
            .filter(|s| s.header == h)
            .flat_map(|s| s.lines.iter_mut())
            .filter_map(|l| match l {
                Line::Kv { key: k, value } if k.eq_ignore_ascii_case(key) => Some(value),
                _ => None,
            })
            .nth(index);
        match line {
            Some(v) => {
                *v = value.to_owned();
                true
            }
            None => false,
        }
    }

    pub fn remove(&mut self, header: &str, key: &str) -> bool {
        let k = key.to_ascii_lowercase();
        let Some(section) = self.section_mut(header) else {
            return false;
        };
        let before = section.lines.len();
        section
            .lines
            .retain(|l| !matches!(l, Line::Kv { key, .. } if key.to_ascii_lowercase() == k));
        section.lines.len() != before
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (i, section) in self.sections.iter().enumerate() {
            let empty = section.header.is_empty() && section.lines.is_empty();
            if empty {
                continue;
            }
            if !section.header.is_empty() {
                if i > 0 && !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&section.header_raw);
                out.push('\n');
            }
            for line in &section.lines {
                match line {
                    Line::Blank => {}
                    Line::Comment(c) => {
                        out.push_str(c);
                        out.push('\n');
                    }
                    Line::Kv { key, value } => {
                        out.push_str(key);
                        out.push('=');
                        out.push_str(value);
                        out.push('\n');
                    }
                }
            }
        }
        out
    }
}

impl fmt::Display for Ini {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tuple_splitting_respects_quotes_and_nesting() {
        let entries = parse_tuple(
            "Difficulty=None,ServerName=\"A, B (C)\",CrossplayPlatforms=(Steam,Xbox,PS5,Mac),Range=(LowerBound=(Type=Inclusive,Value=30.000000),UpperBound=(Type=Exclusive,Value=120.000000)),AdminPassword=\"\"",
        );
        let keys: Vec<_> = entries.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "Difficulty",
                "ServerName",
                "CrossplayPlatforms",
                "Range",
                "AdminPassword"
            ]
        );
        assert_eq!(entries[1].raw, "\"A, B (C)\"");
        assert_eq!(entries[2].raw, "(Steam,Xbox,PS5,Mac)");
        assert!(entries[3].raw.starts_with("(LowerBound="));
        assert_eq!(entries[4].raw, "\"\"");
        assert!(format_tuple(&entries).contains("ServerName=\"A, B (C)\""));
    }

    #[test]
    fn scalar_kinds() {
        assert_eq!(scalar_kind("\"abc\""), Scalar::Str);
        assert_eq!(scalar_kind("True"), Scalar::Bool);
        assert_eq!(scalar_kind("false"), Scalar::Bool);
        assert_eq!(scalar_kind("32"), Scalar::Int);
        assert_eq!(scalar_kind("1.000000"), Scalar::Float);
        assert_eq!(scalar_kind("(Steam,Xbox)"), Scalar::List);
        assert_eq!(scalar_kind("(A=1,B=2)"), Scalar::Tuple);
        assert_eq!(scalar_kind(""), Scalar::Empty);
        assert_eq!(scalar_kind("None"), Scalar::Str);
    }

    #[test]
    fn lists_round_trip() {
        assert_eq!(
            parse_list("(Steam,Xbox,PS5,Mac)"),
            ["Steam", "Xbox", "PS5", "Mac"]
        );
        assert_eq!(
            parse_list("(\"PALBOX\", \"RepairBench\")"),
            ["PALBOX", "RepairBench"]
        );
        assert_eq!(
            format_list(&["Steam".into(), "Xbox".into()]),
            "(Steam,Xbox)"
        );
    }

    #[test]
    fn quote_strips_unrepresentable_characters() {
        assert_eq!(quote("he said \"hi\"\n"), "\"he said hi\"");
        assert_eq!(unquote("\"abc\""), "abc");
        assert_eq!(unquote("abc"), "abc");
    }

    #[test]
    fn ini_round_trip_preserves_comments_and_order() {
        let text = "; tuning\n[/script/engine.engine]\nbSmoothFrameRate=true\n\nFixedFrameRate=120\n[Other]\n; c\nA=1\n";
        let ini = Ini::parse(text);
        assert_eq!(
            ini.get("/SCRIPT/ENGINE.ENGINE", "fixedframerate"),
            Some("120")
        );
        let mut ini = ini.clone();
        ini.set("/script/engine.engine", "bSmoothFrameRate", "false");
        ini.set("/script/engine.engine", "MinDesiredFrameRate", "60");
        ini.set("/brand/new", "X", "1");
        let out = ini.to_text();
        assert!(out.contains("; tuning"));
        assert!(out.contains("bSmoothFrameRate=false"));
        assert!(out.contains("MinDesiredFrameRate=60"));
        assert!(out.contains("[/brand/new]\nX=1"));
        assert!(out.contains("[Other]\n; c\nA=1"));
        // Position of the existing key is preserved.
        let smooth = out.find("bSmoothFrameRate=false").unwrap();
        let fixed = out.find("FixedFrameRate=120").unwrap();
        assert!(smooth < fixed);
        assert!(ini.remove("/script/engine.engine", "bSmoothFrameRate"));
        assert!(!ini.remove("/nope", "x"));
        assert!(Ini::parse(&out).to_text() == out, "re-parse is stable");
    }

    #[test]
    fn blank_lines_are_dropped_but_sections_separated() {
        let ini = Ini::parse("[A]\nx=1\n\n\n[B]\ny=2\n");
        assert_eq!(ini.to_text(), "[A]\nx=1\n\n[B]\ny=2\n");
    }
}
