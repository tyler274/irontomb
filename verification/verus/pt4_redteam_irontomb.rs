// SPDX-FileCopyrightText: Copyright 2026 Tyler Port
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Unbounded Verus SMT proofs for PT-4 defensive hardening (DAB-1163, DAB-1159):
//   - Cross-PR approval/check scoping precondition for merge gate.
//   - Shadow parity report consistency: empty mismatch list cannot mask
//     zero_drift == false or canonical_issues != mirrored_issues.
//   - Rollback drill digest validity requires 64-byte lowercase hex.
//
// Zero assume / admit / external_body / unsafe.

use vstd::prelude::*;

verus! {

pub open spec fn comment_matches_pr(comment_pr_id: u64, target_pr_id: u64) -> bool {
    comment_pr_id == target_pr_id
}

pub open spec fn merge_gate_scoped_approval(
    comment_pr_id: u64,
    target_pr_id: u64,
    is_owner_origin: bool,
    is_approved: bool,
) -> bool {
    comment_matches_pr(comment_pr_id, target_pr_id) && is_owner_origin && is_approved
}

pub proof fn lemma_cross_pr_approval_rejected(
    comment_pr_id: u64,
    target_pr_id: u64,
    is_owner_origin: bool,
    is_approved: bool,
)
    requires
        comment_pr_id != target_pr_id,
    ensures
        !merge_gate_scoped_approval(comment_pr_id, target_pr_id, is_owner_origin, is_approved),
{
}

pub open spec fn shadow_report_consistent(
    zero_drift: bool,
    mismatch_count: nat,
    canonical_issues: nat,
    mirrored_issues: nat,
) -> bool {
    zero_drift && mismatch_count == 0 && canonical_issues == mirrored_issues
}

pub proof fn lemma_tampered_shadow_report_rejected(
    zero_drift: bool,
    mismatch_count: nat,
    canonical_issues: nat,
    mirrored_issues: nat,
)
    ensures
        !shadow_report_consistent(false, 0, canonical_issues, mirrored_issues),
        (canonical_issues != mirrored_issues ==> !shadow_report_consistent(zero_drift, mismatch_count, canonical_issues, mirrored_issues)),
        (mismatch_count > 0 ==> !shadow_report_consistent(zero_drift, mismatch_count, canonical_issues, mirrored_issues)),
{
}

pub open spec fn is_lower_hex_byte(b: u8) -> bool {
    (b >= b'0' && b <= b'9') || (b >= b'a' && b <= b'f')
}

pub open spec fn sha256_hex_valid(len: nat, all_lower_hex: bool) -> bool {
    len == 64 && all_lower_hex
}

pub proof fn lemma_rollback_digest_requires_64_lower_hex(len: nat, all_lower_hex: bool)
    ensures
        !sha256_hex_valid(8, all_lower_hex),
        !sha256_hex_valid(len, false),
        (sha256_hex_valid(len, all_lower_hex) ==> len == 64 && all_lower_hex),
{
}

} // verus!

fn main() {}
