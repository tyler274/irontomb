// SPDX-FileCopyrightText: Copyright 2026 Tyler Port
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// Unbounded Verus SMT proofs for Track 67H (DAB-1165, DAB-1159):
//   - Owner-author-list authorization: spoofed CanonicalOwner origin without
//     allowlist membership is rejected; empty owner list denies all.
//   - Owner-list mutation preserves non-empty validated membership and requires
//     the caller to be in the current owner list.
//   - Salted PBKDF2-HMAC-SHA256 verification fails closed on zero rounds,
//     salt mismatch, or digest mismatch.
//
// Zero assume / admit / external_body / unsafe.

use vstd::prelude::*;

verus! {

pub const TEXT_CANONICAL_OWNER: u8 = 0;

pub open spec fn owner_approval_authorized(
    origin_code: u8,
    author_in_owner_list: bool,
    is_approved: bool,
) -> bool {
    origin_code == TEXT_CANONICAL_OWNER && author_in_owner_list && is_approved
}

pub proof fn lemma_non_owner_approval_rejected(
    origin_code: u8,
    is_approved: bool,
)
    ensures
        !owner_approval_authorized(origin_code, false, is_approved),
        (owner_approval_authorized(origin_code, true, is_approved)
            ==> origin_code == TEXT_CANONICAL_OWNER && is_approved),
{
}

pub open spec fn owner_list_mutation_allowed(
    current_owner_count: nat,
    actor_in_owners: bool,
    next_owner_count: nat,
    all_next_valid: bool,
) -> bool {
    current_owner_count > 0 && actor_in_owners && next_owner_count > 0 && all_next_valid
}

pub proof fn lemma_empty_owner_list_denies_all(
    actor_in_owners: bool,
    next_owner_count: nat,
    all_next_valid: bool,
)
    ensures
        !owner_list_mutation_allowed(0, actor_in_owners, next_owner_count, all_next_valid),
        !owner_list_mutation_allowed(1, actor_in_owners, 0, all_next_valid),
{
}

pub proof fn lemma_owner_list_mutation_preserves_nonempty(
    current_owner_count: nat,
    actor_in_owners: bool,
    next_owner_count: nat,
    all_next_valid: bool,
)
    ensures
        (owner_list_mutation_allowed(
            current_owner_count,
            actor_in_owners,
            next_owner_count,
            all_next_valid,
        ) ==> current_owner_count > 0 && actor_in_owners && next_owner_count > 0 && all_next_valid),
{
}

pub open spec fn kdf_verify_ok(
    rounds: nat,
    secret_non_empty: bool,
    salt_matches: bool,
    digest_matches: bool,
) -> bool {
    rounds > 0 && secret_non_empty && salt_matches && digest_matches
}

pub proof fn lemma_kdf_requires_nonzero_rounds_and_matching_salt_digest(
    rounds: nat,
    secret_non_empty: bool,
    salt_matches: bool,
    digest_matches: bool,
)
    ensures
        !kdf_verify_ok(0, secret_non_empty, salt_matches, digest_matches),
        !kdf_verify_ok(rounds, false, salt_matches, digest_matches),
        !kdf_verify_ok(rounds, secret_non_empty, false, digest_matches),
        !kdf_verify_ok(rounds, secret_non_empty, salt_matches, false),
{
}

} // verus!

fn main() {}
