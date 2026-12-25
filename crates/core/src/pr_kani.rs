//! Zero-`kani::assume` bounded model-checking proofs for `irontomb_core::pr`.

use crate::continuation::{
    MAX_CONTINUATION_PROMPT_BYTES, is_imported_origin_non_canonical, is_valid_prompt_bytes,
};
use crate::cutover_verifier::{
    CUTOVER_PHASE_REJECTED, is_lossless_cutover_approved, is_valid_cutover_transition,
};
use crate::migration::{PROJECT_RANGE_MAX, PROJECT_RANGE_MIN, is_project_number_in_range};
use crate::pr::{
    CiStatus, TEXT_CANONICAL_OWNER, evaluate_merge_gate_raw, is_owner_approval_authorized,
    owner_list_mutation_allowed_raw, status_precedence_rank,
};
use crate::shadow::{
    DIR_CANONICAL_TO_EXTERNAL, DIR_EXTERNAL_TO_CANONICAL, DIR_FROZEN, REQUIRED_SHADOW_DAYS,
    ROLLBACK_SLA_MAX_SECS, is_cutover_approved_raw, rollback_direction_code,
    verify_rollback_drill_raw,
};

#[kani::proof]
fn kani_merge_gate_fail_closed() {
    let is_open: bool = kani::any();
    let actor_is_owner: bool = kani::any();
    let origin_code: u8 = kani::any();
    let owner_approved: bool = kani::any();
    let changes_requested: bool = kani::any();
    let unresolved_threads: u32 = kani::any();
    let failed_checks: u32 = kani::any();
    let pending_checks: u32 = kani::any();
    let total_checks: u32 = kani::any();
    let head_matches_checked: bool = kani::any();

    let allowed = evaluate_merge_gate_raw(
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
    );
    if allowed {
        assert!(is_open);
        assert!(actor_is_owner);
        assert!(origin_code == TEXT_CANONICAL_OWNER);
        assert!(owner_approved);
        assert!(!changes_requested);
        assert!(unresolved_threads == 0);
        assert!(failed_checks == 0);
        assert!(pending_checks == 0);
        assert!(total_checks > 0);
        assert!(head_matches_checked);
    }
}

#[kani::proof]
fn kani_ci_status_failure_rank_strictly_maximal() {
    let st = match kani::any::<u8>() % 6 {
        0 => CiStatus::Queued,
        1 => CiStatus::Running,
        2 => CiStatus::Success,
        3 => CiStatus::Failure,
        4 => CiStatus::Cancelled,
        _ => CiStatus::Skipped,
    };
    let rank = status_precedence_rank(st);
    assert!(rank <= status_precedence_rank(CiStatus::Failure));
    if st != CiStatus::Failure {
        assert!(rank < status_precedence_rank(CiStatus::Failure));
    }
}

#[kani::proof]
fn kani_continuation_prompt_bounds_and_non_canonical_origin() {
    let len: usize = kani::any();
    if is_valid_prompt_bytes(len, MAX_CONTINUATION_PROMPT_BYTES) {
        assert!(len > 0 && len <= MAX_CONTINUATION_PROMPT_BYTES);
    }

    let origin: u8 = kani::any();
    assert_eq!(
        is_imported_origin_non_canonical(origin),
        origin != TEXT_CANONICAL_OWNER
    );
}

#[kani::proof]
fn kani_project_number_range_exact() {
    let n: u16 = kani::any();
    assert_eq!(
        is_project_number_in_range(n),
        (PROJECT_RANGE_MIN..=PROJECT_RANGE_MAX).contains(&n)
    );
}

#[kani::proof]
fn kani_cutover_approved_fail_closed() {
    let days: u32 = kani::any();
    let mismatches: u64 = kani::any();
    let lost: u64 = kani::any();
    let drill_ok: bool = kani::any();
    let elapsed: u64 = kani::any();

    if is_cutover_approved_raw(days, mismatches, lost, drill_ok, elapsed) {
        assert!(days >= REQUIRED_SHADOW_DAYS);
        assert!(mismatches == 0);
        assert!(lost == 0);
        assert!(drill_ok);
        assert!(elapsed < ROLLBACK_SLA_MAX_SECS);
    }
}

#[kani::proof]
fn kani_rollback_drill_sla_and_zero_loss() {
    let hashes_match: bool = kani::any();
    let lost: u64 = kani::any();
    let elapsed: u64 = kani::any();
    let dir_after: u8 = kani::any();

    if verify_rollback_drill_raw(hashes_match, lost, elapsed, dir_after) {
        assert!(hashes_match);
        assert!(lost == 0);
        assert!(elapsed < ROLLBACK_SLA_MAX_SECS);
        assert!(dir_after == DIR_EXTERNAL_TO_CANONICAL);
    }
}

#[kani::proof]
fn kani_shadow_direction_flip_total_and_safe() {
    let cur: u8 = kani::any();
    let next = rollback_direction_code(cur);
    if cur == DIR_EXTERNAL_TO_CANONICAL || cur == DIR_CANONICAL_TO_EXTERNAL || cur == DIR_FROZEN {
        assert!(next == DIR_EXTERNAL_TO_CANONICAL);
    } else {
        assert!(next == DIR_FROZEN);
    }
}

#[kani::proof]
fn kani_owner_approval_requires_list_and_canonical_origin() {
    let origin_code: u8 = kani::any();
    let in_owner_list: bool = kani::any();
    let is_approved: bool = kani::any();

    if is_owner_approval_authorized(origin_code, in_owner_list, is_approved) {
        assert!(origin_code == TEXT_CANONICAL_OWNER);
        assert!(in_owner_list);
        assert!(is_approved);
    }
}

#[kani::proof]
fn kani_owner_list_mutation_fail_closed() {
    let actor_in_owners: bool = kani::any();
    let next_owner_count: u32 = kani::any();
    let all_next_valid: bool = kani::any();

    if owner_list_mutation_allowed_raw(actor_in_owners, next_owner_count, all_next_valid) {
        assert!(actor_in_owners);
        assert!(next_owner_count > 0);
        assert!(all_next_valid);
    }
}

#[kani::proof]
fn kani_lossless_cutover_fail_closed() {
    let clean_days: u32 = kani::any();
    let mismatches: u64 = kani::any();
    let lost_writes: u64 = kani::any();
    let rollback_secs: u64 = kani::any();
    let digests_match: bool = kani::any();
    let linear_count: usize = kani::any();

    if is_lossless_cutover_approved(
        clean_days,
        mismatches,
        lost_writes,
        rollback_secs,
        digests_match,
        linear_count,
    ) {
        assert!(linear_count > 0);
        assert!(clean_days >= REQUIRED_SHADOW_DAYS);
        assert!(mismatches == 0);
        assert!(lost_writes == 0);
        assert!(rollback_secs < ROLLBACK_SLA_MAX_SECS);
        assert!(digests_match);
    }
}

#[kani::proof]
fn kani_cutover_phase_rejected_absorbing() {
    let from: u8 = kani::any();
    let to: u8 = kani::any();
    assert!(!is_valid_cutover_transition(CUTOVER_PHASE_REJECTED, to));
    if from > CUTOVER_PHASE_REJECTED || to > CUTOVER_PHASE_REJECTED {
        assert!(!is_valid_cutover_transition(from, to));
    }
}
