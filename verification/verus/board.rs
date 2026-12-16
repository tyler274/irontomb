use vstd::prelude::*;

verus! {
// Model of Board::create after the maximum existing id has been computed.
pub fn allocate(max: u64) -> (result: Option<u64>)
    ensures
        result.is_none() <==> max == u64::MAX,
        match result {
            Some(id) => id > max && id as int == max as int + 1,
            None => true,
        },
{
    if max == u64::MAX { None } else { Some(max + 1) }
}

// Abstract one row of Board::move_to. Only the three Status discriminants
// are valid. Permission is a caller-supplied policy, not a Board feature.
spec fn transition(row: int, target: int, old: int, requested: int, allowed: bool) -> int {
    if allowed && row == target && 0 <= requested < 3 { requested } else { old }
}

proof fn move_preserves_status(row: int, target: int, old: int, requested: int, allowed: bool)
    requires 0 <= old < 3,
    ensures
        0 <= transition(row, target, old, requested, allowed) < 3,
        row != target ==> transition(row, target, old, requested, allowed) == old,
        allowed && row == target && 0 <= requested < 3 ==>
            transition(row, target, old, requested, allowed) == requested,
{}

proof fn denied_move_is_inert(row: int, target: int, old: int, requested: int)
    ensures transition(row, target, old, requested, false) == old,
{}

// Model a single transaction. The DB must serialize the comparison and write.
spec fn replace(current: int, expected: int, next: int) -> int {
    if current == expected { next } else { current }
}

proof fn replay_is_idempotent(current: int, expected: int, next: int)
    ensures
        replace(replace(current, expected, next), expected, next) == replace(current, expected, next),
        current != expected ==> replace(current, expected, next) == current,
        current == expected ==> replace(current, expected, next) == next,
{}
}
