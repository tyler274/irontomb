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
