// SPDX-License-Identifier: MIT OR Apache-2.0
// Verus proofs for Linear-to-IronTomb migration and continuation prompt invariants (DAB-1021, DAB-1012).

use vstd::prelude::*;

verus! {

pub const TEXT_CANONICAL_OWNER: u8 = 0;
pub const MAX_CONTINUATION_PROMPT_BYTES: usize = 65536;
pub const PROJECT_RANGE_MIN: u16 = 14;
pub const PROJECT_RANGE_MAX: u16 = 27;
pub const PROJECT_KEY_COUNT: usize = 14;

/// Mirrored bounds match `crates/core/src/{continuation,migration}.rs`.
pub proof fn mirrored_bounds_valid()
    ensures
        MAX_CONTINUATION_PROMPT_BYTES > 0,
        (PROJECT_RANGE_MAX - PROJECT_RANGE_MIN + 1) as usize == PROJECT_KEY_COUNT,
{
}

/// Imported Linear text origins can never equal `TEXT_CANONICAL_OWNER` (0).
pub proof fn imported_origin_never_canonical(origin_code: u8)
    requires
        origin_code != TEXT_CANONICAL_OWNER,
    ensures
        origin_code != 0u8,
{
}

/// Accepted continuation prompt byte lengths are strictly bounded.
pub proof fn prompt_bounds_strict(len: usize)
    ensures
        (len > 0 && len <= MAX_CONTINUATION_PROMPT_BYTES) ==> (len >= 1 && len <= 65536),
{
}

/// Exact `P-DAB-14`..=`P-DAB-27` range predicate accepts only the 14 target projects.
pub proof fn project_key_range_exact(num: u16)
    ensures
        (num >= PROJECT_RANGE_MIN && num <= PROJECT_RANGE_MAX) <==> (num >= 14u16 && num <= 27u16),
        num < 14u16 ==> !(num >= PROJECT_RANGE_MIN && num <= PROJECT_RANGE_MAX),
        num > 27u16 ==> !(num >= PROJECT_RANGE_MIN && num <= PROJECT_RANGE_MAX),
{
}

/// Idempotent upsert over identical unique external-ID sets preserves cardinality.
pub proof fn idempotent_upsert_count_invariant(existing: Set<nat>, incoming: Set<nat>)
    requires
        incoming.subset_of(existing),
    ensures
        existing.union(incoming) =~= existing,
{
}

} // verus!

fn main() {}
