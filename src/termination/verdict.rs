//! Decide from the census: which group, or better nothing.

use super::census::{Census, Group, Totals};
use super::process::leaf;
use super::scope::Scope;
use crate::{size, MIB};
use std::cmp::Reverse;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    /// This group grew the most. It caused the shortage.
    Culprit(String),
    /// Nothing grows noticeably. Then a process of the largest group is hit.
    Largest(String),
    /// The culprit cannot be ended from here. Nobody else should pay for it.
    Blocked(String, u64),
    Nothing,
}

const fn killable(group: &Group) -> bool {
    group.best.is_some() && group.own >= group.other
}

/// The group that has grown the most since `base`, by at least `floor`.
/// If it cannot be ended, or mostly cannot, nobody is hit.
pub(super) fn grown(groups: &Census, base: &Totals, floor: u64) -> Option<Verdict> {
    let (_, name, group) = groups
        .iter()
        .map(|(name, group)| {
            let before = base.get(name).copied().unwrap_or(0);
            (group.all().saturating_sub(before), name, group)
        })
        .filter(|(growth, ..)| *growth >= floor)
        .max_by_key(|(growth, name, _)| (*growth, Reverse(name.as_str())))?;
    Some(if killable(group) {
        Verdict::Culprit(name.clone())
    } else {
        Verdict::Blocked(name.clone(), group.all())
    })
}

/// Who gets hit? First the group that grew the most recently, because it
/// caused the shortage. If nothing grows noticeably, the largest own group.
/// If something that cannot be ended is larger, sexy-oom waits until the critical mark.
pub(super) fn decide(
    groups: &Census,
    base: Option<&Totals>,
    total: u64,
    critical: bool,
) -> Verdict {
    let floor = (total / 50).max(64 * MIB);
    if let Some(verdict) = base.and_then(|base| grown(groups, base, floor)) {
        return verdict;
    }
    let own = groups
        .iter()
        .filter(|(_, group)| group.best.is_some())
        .max_by_key(|(name, group)| (group.own, Reverse(name.as_str())));
    let Some((name, group)) = own else {
        return Verdict::Nothing;
    };
    let other = groups
        .iter()
        .max_by_key(|(name, group)| (group.other, Reverse(name.as_str())));
    match other {
        Some((foreign, f)) if !critical && f.other > group.own => {
            Verdict::Blocked(foreign.clone(), f.other)
        }
        _ => Verdict::Largest(name.clone()),
    }
}

pub(super) fn blocked_text(groups: &Census, name: &str, bytes: u64, scope: &Scope) -> String {
    let lead = groups
        .get(name)
        .and_then(|group| group.lead.as_ref())
        .map_or_else(String::new, |(_, process)| format!("{process} in "));
    let why = if scope.everything {
        "is protected. Other programs are spared."
    } else {
        "cannot be ended from here. Your own apps are spared."
    };
    format!(
        "Largest consumer {lead}{} ({}) {why}",
        leaf(name),
        size(bytes)
    )
}

pub(super) fn nothing_text(scope: &Scope) -> String {
    if scope.everything {
        "No suitable process found".into()
    } else {
        format!("No suitable process in {}", scope.relative.display())
    }
}
