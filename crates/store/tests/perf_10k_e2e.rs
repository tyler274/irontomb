//! Reproducible 10,000-issue / 1,000-PR benchmark and end-to-end self-hosted
//! workflow validation (`DAB-1153`, `DAB-1012`).
//!
//! Run explicitly in release mode:
//! `cargo +1.99.1 test --locked --release -p irontomb-store --test perf_10k_e2e -- --ignored --nocapture`

use std::time::Instant;

use irontomb_core::continuation::parse_continuation_prompt;
use irontomb_core::migration::{
    LinearComment, LinearIssue, LinearLabel, LinearMigrationBundle, LinearMilestone, LinearProject,
    LinearRelation, LinearRelationKind,
};
use irontomb_core::pr::{
    CiCheckRun, CiStatus, DiffHunk, DiffLine, DiffLineKind, InlineReviewComment, MergeGateDecision,
    MergeQueueEntry, MergeQueueStatus, PrState, PullRequest, ReviewVerdict, TextOrigin,
    UntrustedText,
};
use irontomb_core::shadow::{
    MirrorDirection, MirrorTarget, ShadowMirrorSnapshot, audit_shadow_parity, sha256_hex,
};
use irontomb_store::Store;
use irontomb_store::shadow_store::{AtomicMirrorDirection, run_staging_rollback_drill};

const ISSUE_COUNT: usize = 10_000;
const PR_COUNT: usize = 1_000;

fn percentile_ms(samples_us: &mut [u128], pct: usize) -> f64 {
    samples_us.sort_unstable();
    let idx = ((samples_us.len() - 1) * pct) / 100;
    samples_us[idx] as f64 / 1000.0
}

fn build_10k_bundle() -> LinearMigrationBundle {
    let prompt_md = "## AI/LLM Continuation Prompt\nResume synthetic 10k workload cleanly.\n";
    let prompt = parse_continuation_prompt(prompt_md, TextOrigin::ExternalImported)
        .expect("parse continuation")
        .expect("some continuation");

    let mut issues = Vec::with_capacity(ISSUE_COUNT);
    let mut comments = Vec::with_capacity(ISSUE_COUNT);
    let mut relations = Vec::with_capacity(ISSUE_COUNT / 2);

    for i in 0..ISSUE_COUNT {
        let ext_id = format!("iss-{i}");
        let parent_ext = if i > 0 && i % 4 != 0 {
            Some(format!("iss-{}", i - (i % 4)))
        } else {
            None
        };
        let status = match i % 4 {
            0 => "Backlog",
            1 => "In Progress",
            2 => "In Review",
            _ => "Done",
        };
        issues.push(LinearIssue {
            external_id: ext_id.clone(),
            identifier: format!("DAB-{i:05}"),
            project_key: "P-DAB-14".into(),
            milestone_external_id: Some("ms-perf".into()),
            parent_external_id: parent_ext,
            title: UntrustedText::from_external(format!("Synthetic issue {i}")),
            description: UntrustedText::from_external(prompt_md),
            ai_continuation_prompt: if i % 2 == 0 {
                Some(prompt.clone())
            } else {
                None
            },
            status: status.into(),
            priority: ((i % 4) + 1) as u8,
            labels: vec!["perf".into(), format!("grp-{}", i % 8)],
            updated_at: "2026-12-25T00:00:00Z".into(),
        });
        comments.push(LinearComment {
            external_id: format!("cmt-{i}"),
            issue_external_id: ext_id.clone(),
            author: "bench".into(),
            body: UntrustedText::from_external("synthetic comment"),
            created_at: "2026-12-25T00:01:00Z".into(),
        });
        if i % 2 == 1 {
            relations.push(LinearRelation {
                external_id: format!("rel-{i}"),
                from_issue_external_id: ext_id,
                to_issue_external_id: format!("iss-{}", i - 1),
                kind: LinearRelationKind::Related,
            });
        }
    }

    LinearMigrationBundle {
        projects: vec![LinearProject {
            external_id: "proj-perf".into(),
            key: "P-DAB-14".into(),
            name: UntrustedText::from_external("Perf 10k"),
            description: UntrustedText::from_external("Synthetic 10k project"),
            synced_at_secs: 1_700_000_000,
        }],
        milestones: vec![LinearMilestone {
            external_id: "ms-perf".into(),
            project_key: "P-DAB-14".into(),
            name: UntrustedText::from_external("Wave 66"),
            target_date: None,
            sort_order: 1,
        }],
        labels: vec![LinearLabel {
            external_id: "lbl-perf".into(),
            name: "perf".into(),
            color: "#0052cc".into(),
        }],
        issues,
        comments,
        relations,
    }
}

fn seed_1k_prs(store: &mut Store) {
    for p in 1..=PR_COUNT as u64 {
        let head_oid = format!("{p:040x}");
        let pr = PullRequest {
            id: p,
            number: p,
            state: PrState::Open,
            title: UntrustedText::from_external(format!("PR #{p}")),
            body: UntrustedText::from_external("Synthetic PR body"),
            author: "bench".into(),
            head_ref: format!("refs/heads/pr-{p}"),
            head_oid: head_oid.clone(),
            base_ref: "refs/heads/main".into(),
            work_item_refs: vec![format!("DAB-{:05}", p % ISSUE_COUNT as u64)],
            revision: 1,
        };
        store.upsert_pull_request(&pr).expect("upsert pr");
        store
            .upsert_diff_hunk(&DiffHunk {
                id: p * 10,
                pull_request_id: p,
                path: "crates/core/src/shadow.rs".into(),
                old_start: 1,
                old_count: 1,
                new_start: 1,
                new_count: 1,
                lines: vec![DiffLine {
                    old_line: Some(1),
                    new_line: Some(1),
                    kind: DiffLineKind::Context,
                    content: UntrustedText::from_external("pub fn sha256_hex"),
                }],
            })
            .expect("upsert hunk");
        store
            .add_inline_review_comment(&InlineReviewComment {
                id: p * 10,
                pull_request_id: p,
                hunk_id: p * 10,
                line_number: 1,
                author: "owner".into(),
                body: UntrustedText::from_canonical_owner("approved"),
                verdict: ReviewVerdict::Approved,
                resolved: true,
                created_at_secs: p,
            })
            .expect("add comment");
        store
            .upsert_ci_check_run(&CiCheckRun {
                id: p * 10,
                pull_request_id: p,
                commit_oid: head_oid.clone(),
                name: "verus".into(),
                status: CiStatus::Success,
                summary: UntrustedText::from_bot("ok"),
                details_url: None,
            })
            .expect("upsert check");
        store
            .enqueue_merge_queue_entry(&MergeQueueEntry {
                id: p * 10,
                pull_request_id: p,
                position: p as u32,
                status: MergeQueueStatus::Ready,
                head_oid,
                queued_at_secs: p,
            })
            .expect("enqueue");
    }
}

#[test]
#[ignore = "synthetic 10k-issue / 1k-PR release benchmark"]
fn bench_10k_issues_1k_prs_e2e() {
    let dir = std::env::temp_dir().join(format!("irontomb-perf-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    let db_path = dir.join("source.sqlite");
    let staging_path = dir.join("staging.sqlite");

    let mut store = Store::open(&db_path).expect("open store");
    // Seed one canonical board issue for the rollback drill.
    store
        .update(|board| {
            board.create("Canonical E2E issue")?;
            Ok(())
        })
        .expect("create issue");

    let bundle = build_10k_bundle();
    let t_import = Instant::now();
    store.import_linear_bundle(&bundle).expect("import 10k");
    let import_ms = t_import.elapsed().as_secs_f64() * 1000.0;

    let t_prs = Instant::now();
    seed_1k_prs(&mut store);
    let seed_prs_ms = t_prs.elapsed().as_secs_f64() * 1000.0;

    // 1. Measure PR merge-gate evaluation (100 PR lookups across 1,000 PRs).
    let mut gate_us = Vec::with_capacity(100);
    for i in 1..=100u64 {
        let pr_id = i * 10;
        let oid = format!("{pr_id:040x}");
        let t0 = Instant::now();
        let decision = store
            .evaluate_pr_merge_gate(pr_id, true, &oid)
            .expect("merge gate");
        gate_us.push(t0.elapsed().as_micros());
        assert_eq!(decision, MergeGateDecision::Allowed);
    }

    // 2. Measure PR diff hunk listing (100 PRs).
    let mut diff_us = Vec::with_capacity(100);
    for i in 1..=100u64 {
        let pr_id = i * 10;
        let t0 = Instant::now();
        let hunks = store.list_diff_hunks(pr_id).expect("diff hunks");
        diff_us.push(t0.elapsed().as_micros());
        assert_eq!(hunks.len(), 1);
    }

    // 3. Measure shadow snapshot load + parity audit (5 runs over 10k issues).
    let expected_snap = ShadowMirrorSnapshot::from_migration_bundle(MirrorTarget::Linear, &bundle);
    let mut snap_us = Vec::with_capacity(5);
    let mut parity_us = Vec::with_capacity(5);
    for _ in 0..5 {
        let t0 = Instant::now();
        let observed = store
            .load_shadow_snapshot(MirrorTarget::Linear)
            .expect("load shadow");
        snap_us.push(t0.elapsed().as_micros());
        assert_eq!(observed.issues.len(), ISSUE_COUNT);

        let t1 = Instant::now();
        let report = audit_shadow_parity(&expected_snap, &observed);
        parity_us.push(t1.elapsed().as_micros());
        assert!(report.zero_drift, "expected clean parity: {report:?}");
    }

    // 4. Measure sha256_hex over a 4 MiB payload (models backup archive hashing).
    let payload = vec![0x5au8; 4 * 1024 * 1024];
    let mut sha_us = Vec::with_capacity(10);
    let mut last_hex = String::new();
    for _ in 0..10 {
        let t0 = Instant::now();
        last_hex = sha256_hex(&payload);
        sha_us.push(t0.elapsed().as_micros());
    }
    assert_eq!(last_hex.len(), 64);

    // 5. End-to-end staging rollback drill (<15m SLA).
    let direction = AtomicMirrorDirection::new(MirrorDirection::CanonicalToExternal);
    let t_drill = Instant::now();
    let drill = run_staging_rollback_drill(&store, &staging_path, &direction, 1, 1)
        .expect("rollback drill");
    let drill_ms = t_drill.elapsed().as_secs_f64() * 1000.0;
    assert!(drill.passed, "drill failed: {drill:?}");

    println!("=== irontomb 10k-issue / 1k-PR E2E profile ===");
    println!("import_10k_issues_ms: {import_ms:.2}");
    println!("seed_1k_prs_ms:       {seed_prs_ms:.2}");
    println!(
        "pr_merge_gate_ms:     p50={:.3} p99={:.3}",
        percentile_ms(&mut gate_us, 50),
        percentile_ms(&mut gate_us, 99)
    );
    println!(
        "pr_diff_hunks_ms:     p50={:.3} p99={:.3}",
        percentile_ms(&mut diff_us, 50),
        percentile_ms(&mut diff_us, 99)
    );
    println!(
        "shadow_load_10k_ms:   p50={:.2} p99={:.2}",
        percentile_ms(&mut snap_us, 50),
        percentile_ms(&mut snap_us, 99)
    );
    println!(
        "shadow_parity_10k_ms: p50={:.2} p99={:.2}",
        percentile_ms(&mut parity_us, 50),
        percentile_ms(&mut parity_us, 99)
    );
    println!(
        "sha256_4mib_ms:       p50={:.2} p99={:.2}",
        percentile_ms(&mut sha_us, 50),
        percentile_ms(&mut sha_us, 99)
    );
    println!(
        "rollback_drill_ms:    {drill_ms:.2} (passed={})",
        drill.passed
    );
    println!("sha256_4mib_digest:   {last_hex}");

    let _ = std::fs::remove_dir_all(&dir);
}
