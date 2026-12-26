// SPDX-License-Identifier: MIT OR Apache-2.0
// Verus proofs for dual-run shadow parity auditing, 7-day cutover gating,
// staging rollback SLA, and mirror direction safety (DAB-1022, DAB-1012).

use vstd::prelude::*;

verus! {

pub const REQUIRED_SHADOW_DAYS: u32 = 7;
pub const ROLLBACK_SLA_MAX_SECS: u64 = 900;

pub const DIR_EXTERNAL_TO_CANONICAL: u8 = 0;
pub const DIR_CANONICAL_TO_EXTERNAL: u8 = 1;
pub const DIR_FROZEN: u8 = 2;

pub open spec fn spec_rollback_direction(cur: u8) -> u8 {
    if cur == DIR_EXTERNAL_TO_CANONICAL || cur == DIR_CANONICAL_TO_EXTERNAL || cur == DIR_FROZEN {
        DIR_EXTERNAL_TO_CANONICAL
    } else {
        DIR_FROZEN
    }
}

pub open spec fn spec_rollback_drill_valid(
    hashes_match: bool,
    lost_writes: u64,
    elapsed_secs: u64,
    direction_after: u8,
) -> bool {
    &&& hashes_match
    &&& lost_writes == 0u64
    &&& elapsed_secs < ROLLBACK_SLA_MAX_SECS
    &&& direction_after == DIR_EXTERNAL_TO_CANONICAL
}

pub open spec fn spec_cutover_approved(
    unique_days: u32,
    total_mismatches: u64,
    total_writes_lost: u64,
    rollback_drill_passed: bool,
    rollback_elapsed_secs: u64,
) -> bool {
    &&& unique_days >= REQUIRED_SHADOW_DAYS
    &&& total_mismatches == 0u64
    &&& total_writes_lost == 0u64
    &&& rollback_drill_passed
    &&& rollback_elapsed_secs < ROLLBACK_SLA_MAX_SECS
}

pub open spec fn spec_archive_linear_allowed() -> bool {
    false
}

/// Approval strictly implies every shadow gate is satisfied and Linear is never auto-archived.
pub proof fn cutover_approved_implies_all_gates(
    unique_days: u32,
    total_mismatches: u64,
    total_writes_lost: u64,
    rollback_drill_passed: bool,
    rollback_elapsed_secs: u64,
)
    requires
        spec_cutover_approved(
            unique_days,
            total_mismatches,
            total_writes_lost,
            rollback_drill_passed,
            rollback_elapsed_secs,
        ),
    ensures
        unique_days >= 7u32,
        total_mismatches == 0u64,
        total_writes_lost == 0u64,
        rollback_drill_passed,
        rollback_elapsed_secs < 900u64,
        !spec_archive_linear_allowed(),
{
}

/// Any parity mismatch or lost write unconditionally blocks cutover.
pub proof fn any_drift_or_loss_blocks_cutover(
    unique_days: u32,
    total_mismatches: u64,
    total_writes_lost: u64,
    rollback_drill_passed: bool,
    rollback_elapsed_secs: u64,
)
    requires
        total_mismatches > 0u64 || total_writes_lost > 0u64 || unique_days < 7u32,
    ensures
        !spec_cutover_approved(
            unique_days,
            total_mismatches,
            total_writes_lost,
            rollback_drill_passed,
            rollback_elapsed_secs,
        ),
{
}

/// Rollback drill at or above 15 minutes (900 seconds) always fails SLA.
pub proof fn rollback_sla_strict_bound(
    hashes_match: bool,
    lost_writes: u64,
    elapsed_secs: u64,
    direction_after: u8,
)
    requires
        elapsed_secs >= ROLLBACK_SLA_MAX_SECS,
    ensures
        !spec_rollback_drill_valid(hashes_match, lost_writes, elapsed_secs, direction_after),
{
}

/// Rollback transition always returns valid states to ExternalToCanonical and invalid states to Frozen.
pub proof fn rollback_direction_total_and_safe(cur: u8)
    ensures
        (cur == DIR_EXTERNAL_TO_CANONICAL
            || cur == DIR_CANONICAL_TO_EXTERNAL
            || cur == DIR_FROZEN) ==> spec_rollback_direction(cur) == DIR_EXTERNAL_TO_CANONICAL,
        (cur > DIR_FROZEN) ==> spec_rollback_direction(cur) == DIR_FROZEN,
        !spec_archive_linear_allowed(),
{
}

/// Rollback transition is idempotent on valid mirror direction codes.
pub proof fn rollback_direction_idempotent(cur: u8)
    requires
        cur <= DIR_FROZEN,
    ensures
        spec_rollback_direction(spec_rollback_direction(cur)) == spec_rollback_direction(cur),
{
}

} // verus!

fn main() {}
