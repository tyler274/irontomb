//! Zero-`kani::assume` bounded model-checking proofs for `irontomb_core::pr`.

use crate::continuation::{
    MAX_CONTINUATION_PROMPT_BYTES, is_imported_origin_non_canonical, is_valid_prompt_bytes,
};
use crate::migration::{PROJECT_RANGE_MAX, PROJECT_RANGE_MIN, is_project_number_in_range};
use crate::pr::{CiStatus, TEXT_CANONICAL_OWNER, evaluate_merge_gate_raw, status_precedence_rank};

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
