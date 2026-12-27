//! Compact already relevance-ranked groups without editing their source records.
//! Competing versions of a fact belong in the same indivisible group.
use serde::Serialize;

/// Recomputed working view; the caller retains all original records.
#[derive(Debug)]
pub struct WorkingView {
    /// Indices of retained groups, in descending input relevance order.
    pub included: Vec<usize>,
    /// Exact serialized byte packet containing complete groups and loss metadata.
    pub packet: Vec<u8>,
    /// Number of groups absent, including upstream omissions.
    pub omitted: usize,
}

/// Fit whole groups in relevance order, skipping groups that do not fit.
/// Recompute on observations, attention changes or a freshness tick; never
/// compact previously compacted data. The caller chooses permissions before
/// ranking, and owns source history. No model, disk or network access occurs.
pub fn compact_ranked<T: Serialize>(
    ranked: &[T],
    upstream_omissions: usize,
    max_bytes: usize,
) -> Result<WorkingView, &'static str> {
    let total = upstream_omissions.saturating_add(ranked.len());
    let base = format!("{{\"groups\":[],\"omitted\":{total}}}").len();
    if base > max_bytes {
        return Err("working view metadata exceeds byte budget");
    }
    let mut used = base;
    let mut included = Vec::new();
    let mut groups: Vec<Vec<u8>> = Vec::new();
    for (index, group) in ranked.iter().enumerate() {
        let encoded = serde_json::to_vec(group).map_err(|_| "invalid working group")?;
        let extra = encoded
            .len()
            .saturating_add(usize::from(!groups.is_empty()));
        if used.saturating_add(extra) <= max_bytes {
            included.push(index);
            used += extra;
            groups.push(encoded);
        }
    }
    let omitted = total.saturating_sub(included.len());
    let mut packet = b"{\"groups\":[".to_vec();
    for (i, group) in groups.into_iter().enumerate() {
        if i > 0 {
            packet.push(b',');
        }
        packet.extend(group);
    }
    packet.extend(format!("],\"omitted\":{omitted}}}").bytes());
    Ok(WorkingView {
        included,
        packet,
        omitted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn groups_are_atomic_and_recomputed_from_source() -> Result<(), &'static str> {
        let source = vec![
            vec!["long".repeat(100), "conflicting alternative".into()],
            vec!["fresh".into()],
        ];
        let small = compact_ranked(&source, 2, 60)?;
        assert_eq!(small.included, [1]);
        assert_eq!(small.omitted, 3);
        assert!(small.packet.len() <= 60);
        let wide = compact_ranked(&source, 2, 1024)?;
        assert_eq!(wide.included, [0, 1]);
        let value: serde_json::Value =
            serde_json::from_slice(&wide.packet).map_err(|_| "invalid JSON")?;
        assert_eq!(value["groups"][0][1], "conflicting alternative");
        assert_eq!(wide.omitted, 2);
        assert!(compact_ranked(&source, 0, 4).is_err());
        Ok(())
    }
}
