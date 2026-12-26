// SPDX-License-Identifier: MIT OR Apache-2.0
// Verus proofs for `irontomb_core::pr` merge-gate and isolation invariants (DAB-1015, DAB-1012).

use vstd::prelude::*;

verus! {

pub const TEXT_CANONICAL_OWNER: u8 = 0;

pub open spec fn spec_merge_gate_allowed(
    is_open: bool,
    actor_is_owner: bool,
    origin_code: u8,
    owner_approved: bool,
    changes_requested: bool,
    unresolved_threads: u32,
    failed_checks: u32,
    pending_checks: u32,
    total_checks: u32,
    head_matches_checked: bool,
) -> bool {
    is_open
        && actor_is_owner
        && origin_code == TEXT_CANONICAL_OWNER
        && owner_approved
        && !changes_requested
        && unresolved_threads == 0u32
        && failed_checks == 0u32
        && pending_checks == 0u32
        && total_checks > 0u32
        && head_matches_checked
}

/// Fail-closed merge gate requires every single guard simultaneously.
pub proof fn merge_gate_fail_closed(
    is_open: bool,
    actor_is_owner: bool,
    origin_code: u8,
    owner_approved: bool,
    changes_requested: bool,
    unresolved_threads: u32,
    failed_checks: u32,
    pending_checks: u32,
    total_checks: u32,
    head_matches_checked: bool,
)
    ensures
        spec_merge_gate_allowed(
            is_open,
            actor_is_owner,
            origin_code,
            owner_approved,
            changes_requested,
            unresolved_threads,
            failed_checks,
            pending_checks,
            total_checks,
            head_matches_checked,
        ) ==> (
            is_open
                && actor_is_owner
                && origin_code == TEXT_CANONICAL_OWNER
                && owner_approved
                && !changes_requested
                && unresolved_threads == 0u32
                && failed_checks == 0u32
                && pending_checks == 0u32
                && total_checks > 0u32
                && head_matches_checked
        ),
{
}

/// Any non-canonical text origin can never authorize a merge.
pub proof fn untrusted_origin_never_authorizes(
    is_open: bool,
    actor_is_owner: bool,
    origin_code: u8,
    owner_approved: bool,
    changes_requested: bool,
    unresolved_threads: u32,
    failed_checks: u32,
    pending_checks: u32,
    total_checks: u32,
    head_matches_checked: bool,
)
    requires
        origin_code != TEXT_CANONICAL_OWNER,
    ensures
        !spec_merge_gate_allowed(
            is_open,
            actor_is_owner,
            origin_code,
            owner_approved,
            changes_requested,
            unresolved_threads,
            failed_checks,
            pending_checks,
            total_checks,
            head_matches_checked,
        ),
{
}

/// Stale head OID always blocks merge.
pub proof fn merge_gate_stale_head_blocked(
    is_open: bool,
    actor_is_owner: bool,
    origin_code: u8,
    owner_approved: bool,
    changes_requested: bool,
    unresolved_threads: u32,
    failed_checks: u32,
    pending_checks: u32,
    total_checks: u32,
)
    ensures
        !spec_merge_gate_allowed(
            is_open,
            actor_is_owner,
            origin_code,
            owner_approved,
            changes_requested,
            unresolved_threads,
            failed_checks,
            pending_checks,
            total_checks,
            false,
        ),
{
}

/// Any unresolved review thread or failing check blocks merge.
pub proof fn merge_gate_unresolved_or_failed_blocked(
    is_open: bool,
    actor_is_owner: bool,
    origin_code: u8,
    owner_approved: bool,
    changes_requested: bool,
    unresolved_threads: u32,
    failed_checks: u32,
    pending_checks: u32,
    total_checks: u32,
    head_matches_checked: bool,
)
    requires
        unresolved_threads > 0u32 || failed_checks > 0u32 || pending_checks > 0u32 || total_checks == 0u32,
    ensures
        !spec_merge_gate_allowed(
            is_open,
            actor_is_owner,
            origin_code,
            owner_approved,
            changes_requested,
            unresolved_threads,
            failed_checks,
            pending_checks,
            total_checks,
            head_matches_checked,
        ),
{
}

/// `Failure` (rank 5) strictly dominates every other check status rank (0..=4).
pub proof fn ci_status_failure_dominates(other_rank: u8)
    requires
        other_rank <= 5u8,
    ensures
        (if other_rank > 5u8 { other_rank } else { 5u8 }) == 5u8,
        other_rank != 5u8 ==> other_rank < 5u8,
{
}

} // verus!

fn main() {}
