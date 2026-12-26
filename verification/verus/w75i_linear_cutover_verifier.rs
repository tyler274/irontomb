// Unbounded Verus SMT proofs for the lossless Linear-to-Irontomb cutover
// verifier (DAB-1361, DAB-1022).

use vstd::prelude::*;

verus! {

pub const REQUIRED_SHADOW_DAYS: u32 = 7;
pub const ROLLBACK_SLA_MAX_SECS: u64 = 900;
pub const MAX_CUTOVER_CHECKPOINTS: usize = 64;
pub const CUTOVER_PHASE_SHADOWING: u8 = 0;
pub const CUTOVER_PHASE_PARITY_VERIFIED: u8 = 1;
pub const CUTOVER_PHASE_ROLLBACK_VERIFIED: u8 = 2;
pub const CUTOVER_PHASE_READY_MANUAL: u8 = 3;
pub const CUTOVER_PHASE_REJECTED: u8 = 4;

pub open spec fn spec_lossless_cutover_approved(
    clean_days: u32,
    mismatches: u64,
    lost_writes: u64,
    rollback_secs: u64,
    digests_match: bool,
    linear_count: usize,
) -> bool {
    linear_count > 0
        && clean_days >= REQUIRED_SHADOW_DAYS
        && mismatches == 0
        && lost_writes == 0
        && rollback_secs < ROLLBACK_SLA_MAX_SECS
        && digests_match
}

pub open spec fn spec_valid_cutover_transition(from: u8, to: u8) -> bool {
    if from == CUTOVER_PHASE_REJECTED
        || from > CUTOVER_PHASE_REJECTED
        || to > CUTOVER_PHASE_REJECTED
    {
        false
    } else if to == CUTOVER_PHASE_REJECTED {
        true
    } else {
        (from == CUTOVER_PHASE_SHADOWING && to == CUTOVER_PHASE_PARITY_VERIFIED)
            || (from == CUTOVER_PHASE_PARITY_VERIFIED && to == CUTOVER_PHASE_ROLLBACK_VERIFIED)
            || (from == CUTOVER_PHASE_ROLLBACK_VERIFIED && to == CUTOVER_PHASE_READY_MANUAL)
    }
}

proof fn lemma_approved_implies_nonempty_linear(
    d: u32,
    m: u64,
    l: u64,
    s: u64,
    h: bool,
    n: usize,
)
    requires
        spec_lossless_cutover_approved(d, m, l, s, h, n),
    ensures
        n > 0,
{
}

proof fn lemma_approved_implies_seven_clean_days(
    d: u32,
    m: u64,
    l: u64,
    s: u64,
    h: bool,
    n: usize,
)
    requires
        spec_lossless_cutover_approved(d, m, l, s, h, n),
    ensures
        d >= REQUIRED_SHADOW_DAYS,
{
}

proof fn lemma_approved_implies_zero_drift_and_loss(
    d: u32,
    m: u64,
    l: u64,
    s: u64,
    h: bool,
    n: usize,
)
    requires
        spec_lossless_cutover_approved(d, m, l, s, h, n),
    ensures
        m == 0 && l == 0,
{
}

proof fn lemma_approved_implies_sla_and_digest(
    d: u32,
    m: u64,
    l: u64,
    s: u64,
    h: bool,
    n: usize,
)
    requires
        spec_lossless_cutover_approved(d, m, l, s, h, n),
    ensures
        s < ROLLBACK_SLA_MAX_SECS && h,
{
}

proof fn lemma_nonzero_mismatch_blocks_cutover(
    d: u32,
    m: u64,
    l: u64,
    s: u64,
    h: bool,
    n: usize,
)
    requires
        m > 0,
    ensures
        !spec_lossless_cutover_approved(d, m, l, s, h, n),
{
}

proof fn lemma_lost_write_blocks_cutover(
    d: u32,
    m: u64,
    l: u64,
    s: u64,
    h: bool,
    n: usize,
)
    requires
        l > 0,
    ensures
        !spec_lossless_cutover_approved(d, m, l, s, h, n),
{
}

proof fn lemma_bad_digest_blocks_cutover(
    d: u32,
    m: u64,
    l: u64,
    s: u64,
    n: usize,
)
    ensures
        !spec_lossless_cutover_approved(d, m, l, s, false, n),
{
}

proof fn lemma_sla_exceeded_blocks_cutover(
    d: u32,
    m: u64,
    l: u64,
    s: u64,
    h: bool,
    n: usize,
)
    requires
        s >= ROLLBACK_SLA_MAX_SECS,
    ensures
        !spec_lossless_cutover_approved(d, m, l, s, h, n),
{
}

proof fn lemma_rejected_phase_absorbing(to: u8)
    ensures
        !spec_valid_cutover_transition(CUTOVER_PHASE_REJECTED, to),
{
}

proof fn lemma_out_of_range_phase_rejected(from: u8, to: u8)
    requires
        from > CUTOVER_PHASE_REJECTED || to > CUTOVER_PHASE_REJECTED,
    ensures
        !spec_valid_cutover_transition(from, to),
{
}

proof fn lemma_any_active_phase_can_reject(from: u8)
    requires
        from < CUTOVER_PHASE_REJECTED,
    ensures
        spec_valid_cutover_transition(from, CUTOVER_PHASE_REJECTED),
{
}

proof fn lemma_cannot_skip_parity_or_rollback()
    ensures
        !spec_valid_cutover_transition(CUTOVER_PHASE_SHADOWING, CUTOVER_PHASE_READY_MANUAL),
        !spec_valid_cutover_transition(CUTOVER_PHASE_PARITY_VERIFIED, CUTOVER_PHASE_READY_MANUAL),
{
}

proof fn lemma_ready_manual_strictly_monotone(from: u8, to: u8)
    requires
        spec_valid_cutover_transition(from, to),
        to != CUTOVER_PHASE_REJECTED,
    ensures
        from < to,
{
}

proof fn lemma_witness_non_vacuous()
    ensures
        spec_lossless_cutover_approved(7, 0, 0, 42, true, 1),
        !spec_lossless_cutover_approved(6, 0, 0, 42, true, 1),
        !spec_lossless_cutover_approved(7, 0, 0, 900, true, 1),
        spec_valid_cutover_transition(CUTOVER_PHASE_SHADOWING, CUTOVER_PHASE_PARITY_VERIFIED),
        spec_valid_cutover_transition(CUTOVER_PHASE_PARITY_VERIFIED, CUTOVER_PHASE_ROLLBACK_VERIFIED),
        spec_valid_cutover_transition(CUTOVER_PHASE_ROLLBACK_VERIFIED, CUTOVER_PHASE_READY_MANUAL),
{
}

fn main() {}

} // verus!
