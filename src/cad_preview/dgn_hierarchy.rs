//! V8 complex headers may count every following component in the subtree.
//! Counting only immediate children in such files nests sibling cells together.
use anyhow::{Context, Result, ensure};
use ezdgn_core::{DgnError, V8Document, V8Element, V8ScanOptions, read_v8};

#[derive(Clone, Copy)]
struct Record {
    component: bool,
    descendants: usize,
}

fn record(e: &V8Element) -> Result<Record> {
    let component = e.raw.role.is_component();
    // The type-39 header flag is also used for the first B-Rep payload.
    // Its offset 0x68 contains kernel data, never a graphical child count.
    // The body and its continuation records are components of the same cell.
    let body = e.raw.element_type == 39
        && component
        && e.raw.primary_bytes().get(40..48) == Some(b"rtSdpeRB");
    let descendants = if e.raw.role.is_header() && !body {
        e.data
            .declared_child_count()
            .context("Missing V8 component count")?
    } else {
        0
    };
    Ok(Record {
        component,
        descendants,
    })
}

fn parent_indices(
    records: impl ExactSizeIterator<Item = Result<Record>>,
    max_depth: usize,
) -> Result<Vec<Option<usize>>> {
    let count = records.len();
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut parents = Vec::with_capacity(count);
    for (index, item) in records.enumerate() {
        let Record {
            component,
            descendants,
        } = item?;
        while stack.last().is_some_and(|&(_, end)| end < index) {
            stack.pop();
        }
        ensure!(
            component != stack.is_empty(),
            "Unexpected V8 component boundary at {index}"
        );
        parents.push(stack.last().map(|&(parent, _)| parent));
        if descendants == 0 {
            continue;
        }
        let end = index
            .checked_add(descendants)
            .context("V8 component count overflow")?;
        ensure!(
            end < count
                && stack
                    .last()
                    .is_none_or(|&(_, parent_end)| end <= parent_end),
            "V8 component interval outside parent at {index}"
        );
        ensure!(
            stack.len() < max_depth,
            "V8 hierarchy exceeds depth {max_depth} at {index}"
        );
        stack.push((index, end));
    }
    Ok(parents)
}

fn repair(elements: &mut [V8Element], limit: usize) -> Result<usize> {
    // A complete immediate-child hierarchy is unambiguous. Keep it unchanged
    // for writers using that convention, subject to the original depth bound.
    let mut direct = true;
    let mut depths = Vec::with_capacity(elements.len());
    for (i, e) in elements.iter().enumerate() {
        let r = record(e)?;
        ensure!(
            e.index == i && e.parent_index.is_none_or(|n| n < i),
            "Invalid V8 record order at {i}"
        );
        let depth = e.parent_index.map_or(0, |n| depths[n] + 1);
        depths.push(depth);
        direct &= r.component == e.parent_index.is_some()
            && r.descendants == e.child_indices.len()
            && depth <= limit;
    }
    if direct {
        return Ok(0);
    }
    let parents = parent_indices(elements.iter().map(record), limit)?;
    let mut changed = 0;
    for (e, &parent) in elements.iter().zip(&parents) {
        if e.parent_index == parent {
            continue;
        }
        // ezdgn has already resolved mesh and matrix data. Never reuse those
        // objects under an inferred hierarchy with different mesh ownership.
        ensure!(
            parent.is_some_and(|i| elements[i].raw.element_type == 2)
                && e.parent_index
                    .is_some_and(|i| matches!(elements[i].raw.element_type, 2 | 39)),
            "Unsupported V8 parent change at {}",
            e.index
        );
        changed += 1;
    }
    if changed > 0 {
        for (e, &parent) in elements.iter_mut().zip(&parents) {
            e.parent_index = parent;
            e.child_indices.clear();
        }
        for (i, parent) in parents.into_iter().enumerate() {
            if let Some(p) = parent {
                elements[p].child_indices.push(i);
            }
        }
    }
    Ok(changed)
}

pub(super) fn read(bytes: &[u8]) -> Result<(V8Document, Vec<usize>)> {
    let options = V8ScanOptions::default();
    let mut doc = match read_v8(bytes, options) {
        // Only grant extra room to the dependency's iterative scan, and only
        // for this error. The verified hierarchy retains the original limit.
        Err(DgnError::V8HierarchyDepthLimitExceeded { .. }) => read_v8(
            bytes,
            V8ScanOptions {
                max_hierarchy_depth: 512,
                ..options
            },
        )?,
        other => other?,
    };
    let mut corrections = Vec::new();
    for model in &mut doc.models {
        corrections.push(
            repair(&mut model.elements, options.max_hierarchy_depth).with_context(|| {
                format!("Invalid V8 hierarchy in model {}", model.metadata.index)
            })?,
        );
    }
    Ok((doc, corrections))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parents(rows: &[(bool, usize)], limit: usize) -> Result<Vec<Option<usize>>> {
        parent_indices(
            rows.iter().map(|&(component, descendants)| {
                Ok(Record {
                    component,
                    descendants,
                })
            }),
            limit,
        )
    }

    #[test]
    fn subtree_counts_close_siblings_at_their_record_boundaries() {
        let rows = [
            (false, 6),
            (true, 2),
            (true, 1),
            (true, 0),
            (true, 1),
            (true, 0),
            (true, 0),
            (false, 0),
        ];
        assert_eq!(
            parents(&rows, 3).unwrap(),
            [
                None,
                Some(0),
                Some(1),
                Some(2),
                Some(0),
                Some(4),
                Some(0),
                None
            ]
        );
        assert!(parents(&rows, 2).is_err());
    }

    #[test]
    fn invalid_or_crossing_intervals_cannot_be_repaired() {
        assert!(parents(&[(true, 0)], 256).is_err());
        assert!(parents(&[(false, 1), (false, 0)], 256).is_err());
        assert!(parents(&[(false, 1), (true, 1), (true, 0)], 256).is_err());
        assert!(parents(&[(false, 1)], 256).is_err());
        assert!(parents(&[(false, 1), (true, usize::MAX)], 256).is_err());
    }
}
