// Unbounded Verus formal invariants for IronTomb continuous drift reporter
// and automated rollback trigger policy (DAB-1483, DAB-1022, DAB-1361).

use vstd::prelude::*;

verus! {

pub spec const REQUIRED_SHADOW_DAYS: u32 = 7;

pub spec const DRIFT_ACTION_CONTINUE_SHADOW: u8 = 0;
pub spec const DRIFT_ACTION_TRIGGER_ROLLBACK: u8 = 1;
pub spec const DRIFT_ACTION_MANUAL_CUTOVER_ELIGIBLE: u8 = 2;

pub open spec fn evaluate_drift_action_spec(
    unique_clean_days: u32,
    total_mismatches: u64,
    total_writes_lost: u64,
    metadata_inconsistent: bool,
) -> u8 {
    if total_mismatches > 0 || total_writes_lost > 0 || metadata_inconsistent {
        DRIFT_ACTION_TRIGGER_ROLLBACK
    } else if unique_clean_days >= REQUIRED_SHADOW_DAYS {
        DRIFT_ACTION_MANUAL_CUTOVER_ELIGIBLE
    } else {
        DRIFT_ACTION_CONTINUE_SHADOW
    }
}

pub open spec fn archive_linear_allowed_spec() -> bool {
    false
}

pub open spec fn shadow_outbound_writes_allowed_spec() -> bool {
    false
}

pub proof fn lemma_any_drift_or_loss_triggers_rollback(
    unique_clean_days: u32,
    total_mismatches: u64,
    total_writes_lost: u64,
    metadata_inconsistent: bool,
)
    ensures
        (total_mismatches > 0 || total_writes_lost > 0 || metadata_inconsistent) ==>
            evaluate_drift_action_spec(
                unique_clean_days,
                total_mismatches,
                total_writes_lost,
                metadata_inconsistent,
            ) == DRIFT_ACTION_TRIGGER_ROLLBACK,
{
}

pub proof fn lemma_manual_review_requires_seven_clean_days(
    unique_clean_days: u32,
    total_mismatches: u64,
    total_writes_lost: u64,
    metadata_inconsistent: bool,
)
    ensures
        evaluate_drift_action_spec(
            unique_clean_days,
            total_mismatches,
            total_writes_lost,
            metadata_inconsistent,
        ) == DRIFT_ACTION_MANUAL_CUTOVER_ELIGIBLE ==>
            (unique_clean_days >= REQUIRED_SHADOW_DAYS
                && total_mismatches == 0
                && total_writes_lost == 0
                && !metadata_inconsistent),
{
}

pub proof fn lemma_auto_archive_and_shadow_writes_always_forbidden()
    ensures
        !archive_linear_allowed_spec(),
        !shadow_outbound_writes_allowed_spec(),
{
}

fn main() {}

} // verus!
