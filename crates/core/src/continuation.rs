//! Typed `## AI/LLM Continuation Prompt` block parser with strict
//! [`UntrustedText`] provenance isolation (`DAB-1021`, `DAB-1012`).
//!
//! Pure, I/O-free, and strictly `#![forbid(unsafe_code)]`. Imported prompt
//! blocks always preserve their caller-supplied provenance and never elevate
//! external text into [`TextOrigin::CanonicalOwner`].

use serde::{Deserialize, Serialize};

use crate::pr::{TEXT_CANONICAL_OWNER, TextOrigin, UntrustedText};

/// Exact ATX heading introducing a continuation prompt block.
pub const CONTINUATION_PROMPT_HEADING: &str = "## AI/LLM Continuation Prompt";
/// Maximum accepted byte length for an extracted continuation prompt block.
pub const MAX_CONTINUATION_PROMPT_BYTES: usize = 65_536;

/// Typed representation of an extracted continuation prompt block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiContinuationPrompt {
    /// Heading matched during extraction.
    pub heading: String,
    /// Prompt body isolated as display/data-only text.
    pub body: UntrustedText,
    /// Whether the block contained at least one fenced code block.
    pub has_code_fence: bool,
    /// Number of lines in the extracted body.
    pub line_count: usize,
}

/// Pure scalar byte-bound predicate matching the Verus and Kani proofs.
#[must_use]
pub const fn is_valid_prompt_bytes(len: usize, max_len: usize) -> bool {
    len > 0 && len <= max_len
}

/// Pure scalar provenance check verifying imported data is never canonical.
#[must_use]
pub const fn is_imported_origin_non_canonical(origin_code: u8) -> bool {
    origin_code != TEXT_CANONICAL_OWNER
}

fn wrap_with_origin(raw: String, origin: TextOrigin) -> UntrustedText {
    match origin {
        TextOrigin::CanonicalOwner => UntrustedText::from_canonical_owner(raw),
        TextOrigin::ExternalImported => UntrustedText::from_external(raw),
        TextOrigin::BotGenerated => UntrustedText::from_bot(raw),
    }
}

fn fence_marker(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start();
    let ch = trimmed.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == ch).count();
    if count >= 3 { Some((ch, count)) } else { None }
}

fn is_section_boundary(line: &str) -> bool {
    let trimmed = line.trim_end();
    trimmed.starts_with("# ") || trimmed.starts_with("## ")
}

/// Extracts and validates the first `## AI/LLM Continuation Prompt` block in
/// `markdown`, respecting fenced code blocks so nested `#` / `##` headings
/// inside code fences do not truncate the prompt.
///
/// Returns `Ok(None)` when the heading is absent or its body is blank.
/// Returns `Err(...)` when the extracted body exceeds
/// [`MAX_CONTINUATION_PROMPT_BYTES`].
pub fn parse_continuation_prompt(
    markdown: &str,
    origin: TextOrigin,
) -> Result<Option<AiContinuationPrompt>, String> {
    let mut collecting = false;
    let mut active_fence: Option<(char, usize)> = None;
    let mut has_code_fence = false;
    let mut captured: Vec<&str> = Vec::new();

    for raw_line in markdown.lines() {
        let line = raw_line.trim_end_matches('\r');
        if !collecting {
            if line.trim_end() == CONTINUATION_PROMPT_HEADING {
                collecting = true;
            }
            continue;
        }

        if let Some((fence_ch, fence_len)) = fence_marker(line) {
            has_code_fence = true;
            match active_fence {
                None => active_fence = Some((fence_ch, fence_len)),
                Some((open_ch, open_len))
                    if fence_ch == open_ch
                        && fence_len >= open_len
                        && line.trim_start().chars().all(|c| c == fence_ch) =>
                {
                    active_fence = None;
                }
                Some(_) => {}
            }
            captured.push(line);
            continue;
        }

        if active_fence.is_none() && is_section_boundary(line) {
            break;
        }
        captured.push(line);
    }

    if !collecting {
        return Ok(None);
    }

    while captured.first().is_some_and(|l| l.trim().is_empty()) {
        captured.remove(0);
    }
    while captured.last().is_some_and(|l| l.trim().is_empty()) {
        captured.pop();
    }
    if captured.is_empty() {
        return Ok(None);
    }

    let joined = captured.join("\n");
    if !is_valid_prompt_bytes(joined.len(), MAX_CONTINUATION_PROMPT_BYTES) {
        return Err(format!(
            "Continuation prompt exceeds {} bytes (got {})",
            MAX_CONTINUATION_PROMPT_BYTES,
            joined.len()
        ));
    }

    Ok(Some(AiContinuationPrompt {
        heading: CONTINUATION_PROMPT_HEADING.to_owned(),
        body: wrap_with_origin(joined, origin),
        has_code_fence,
        line_count: captured.len(),
    }))
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;

    #[test]
    fn extracts_prompt_across_nested_headings_inside_code_fences() {
        let md = "\
# Overview
Some intro text.

## AI/LLM Continuation Prompt
Read the spec first.
```markdown
## Nested Heading Inside Fence
Keep going!
```
Finish with tests.

## Next Section
Do not include this line.
";
        let prompt = parse_continuation_prompt(md, TextOrigin::ExternalImported)
            .expect("valid")
            .expect("present");
        assert_eq!(prompt.body.origin(), TextOrigin::ExternalImported);
        assert!(prompt.has_code_fence);
        assert!(
            prompt
                .body
                .display_only()
                .contains("## Nested Heading Inside Fence")
        );
        assert!(prompt.body.display_only().contains("Finish with tests."));
        assert!(
            !prompt
                .body
                .display_only()
                .contains("Do not include this line.")
        );
        assert_eq!(prompt.body.into_owner_control_payload(true), None);
    }

    #[test]
    fn returns_none_when_absent_or_blank_and_errors_when_oversized() {
        assert_eq!(
            parse_continuation_prompt("# Just a title\n", TextOrigin::ExternalImported).unwrap(),
            None
        );
        assert_eq!(
            parse_continuation_prompt(
                "## AI/LLM Continuation Prompt\n   \n## After\n",
                TextOrigin::ExternalImported
            )
            .unwrap(),
            None
        );
        let huge = format!(
            "## AI/LLM Continuation Prompt\n{}\n",
            "x".repeat(MAX_CONTINUATION_PROMPT_BYTES + 1)
        );
        assert!(parse_continuation_prompt(&huge, TextOrigin::ExternalImported).is_err());
    }
}
