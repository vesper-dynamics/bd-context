//! Preserve the observation schema under pressure. Drop suffixes of large
//! collections first. Never turn serialized JSON into a quoted prefix.
use super::{CleanStats, clean_value};
use serde_json::{Value, json};

fn largest(value: &mut Value, arrays: bool) -> Option<(usize, &mut Value)> {
    match value {
        Value::Array(a) if arrays && a.len() > 1 => Some((value.to_string().len(), value)),
        Value::Array(a) => a
            .iter_mut()
            .filter_map(|v| largest(v, arrays))
            .max_by_key(|p| p.0),
        Value::Object(m) => m
            .iter_mut()
            .filter(|(k, _)| !matches!(k.as_str(), "source" | "path" | "id" | "scope" | "priority"))
            .filter_map(|(_, v)| largest(v, arrays))
            .max_by_key(|p| p.0),
        Value::String(s) if !arrays && !s.is_empty() => Some((s.len(), value)),
        _ => None,
    }
}

/// Clean a host observation object, preserving provenance and explicit loss.
/// A ceiling too small for even coverage metadata fails closed.
pub fn compact_observation(
    input: &Value,
    limit: usize,
) -> Result<(Value, CleanStats), &'static str> {
    compact(input, limit, false)
}

pub(crate) fn compact(
    input: &Value,
    limit: usize,
    ranked: bool,
) -> Result<(Value, CleanStats), &'static str> {
    let (mut out, mut stats) = clean_value(input, usize::MAX);
    let mut omitted = out["omitted_entries"].as_u64().unwrap_or(0) as usize;
    loop {
        let size = out.to_string().len();
        if size <= limit {
            return Ok((out, stats));
        }
        if !out.is_object() {
            return Err("expected observation object");
        }
        out["partial"] = json!(true);
        if ranked && out.get("guide").is_some() {
            // A long generic guide must not displace fresh, selected facts.
            if let Some(map) = out.as_object_mut() {
                map.remove("guide");
            }
            out["guide_omitted"] = json!(true);
        } else if !ranked && let Some((bytes, Value::Array(items))) = largest(&mut out, true) {
            // Estimate how many trailing entries will reclaim the deficit.
            // Keep the first entry as a sample even for a very large array.
            let remove = (size - limit)
                .saturating_mul(items.len())
                .div_ceil(bytes)
                .clamp(1, items.len() - 1);
            items.truncate(items.len() - remove);
            omitted = omitted.saturating_add(remove);
            out["omitted_entries"] = json!(omitted);
        } else if let Some((len, Value::String(s))) = largest(&mut out, false) {
            // Reserve the flag before measuring the shortened leaf again.
            let reserve = if stats.clipped_strings == 0 { 16 } else { 0 };
            s.truncate(s.floor_char_boundary(len.saturating_sub(size - limit + reserve)));
            stats.clipped_strings += 1;
            out["clipped"] = json!(true);
        } else {
            return Err("observation structure exceeds byte budget");
        }
    }
}
