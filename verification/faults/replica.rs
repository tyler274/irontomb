//! In-memory replica faults over the workspace command log. No persistence.
#![forbid(unsafe_code)]
use irontomb_core::operations::{Action, Command, Error, Id, Workspace};
use std::env;

fn id(value: u64) -> Id {
    Id::new(value).unwrap()
}

fn command(number: u64, expected: u64, action: Action) -> Command {
    Command {
        workspace: id(1),
        operation: id(number),
        expected_revision: expected,
        action,
    }
}

fn setup() -> Workspace {
    let mut ws = Workspace::new(id(1), id(1));
    let create = Command {
        workspace: id(1),
        operation: id(1),
        expected_revision: 0,
        action: Action::CreateProject {
            project: id(10),
            states: vec![id(11)],
        },
    };
    assert_eq!(ws.apply(id(1), create), Ok(1));
    ws
}

fn create_item(operation: u64, expected: u64, item: u64, title: &str) -> Command {
    command(
        operation,
        expected,
        Action::Create {
            project: id(10),
            item: id(item),
            title: title.into(),
            state: id(11),
            rank: item as i64,
        },
    )
}

fn snapshot(ws: &Workspace) -> (u64, Vec<(u64, String)>) {
    let items = ws
        .items(id(1), id(1), id(10))
        .unwrap()
        .into_iter()
        .map(|item| (item.id.get(), item.title.clone()))
        .collect();
    (ws.revision(), items)
}

fn seed_titles(seed: u64) -> (String, String) {
    (format!("alpha-{seed}"), format!("beta-{seed}"))
}

fn fault_free(seed: u64) -> Result<Workspace, String> {
    let (alpha, beta) = seed_titles(seed);
    let mut ws = setup();
    ws.apply(id(1), create_item(2, 1, 40, &alpha))
        .map_err(|e| format!("{e:?}"))?;
    ws.apply(id(1), create_item(3, 2, 50, &beta))
        .map_err(|e| format!("{e:?}"))?;
    Ok(ws)
}

fn recovered(seed: u64, corrupt: bool, minimal: bool) -> Result<Workspace, String> {
    let (alpha, beta) = seed_titles(seed);
    let first = create_item(2, 1, 40, &alpha);
    let second = create_item(3, 2, 50, &beta);
    // Partitioned replica starts from the shared prefix only.
    let mut replica = setup();
    if !minimal {
        // Reordered delivery: the later create arrives first and must stay stale.
        match replica.apply(id(1), second.clone()) {
            Err(Error::Stale { current: 1 }) => {}
            other => return Err(format!("reordered write was not rejected: {other:?}")),
        }
    }
    replica
        .apply(id(1), first.clone())
        .map_err(|e| format!("{e:?}"))?;
    if !minimal {
        // Duplicate delivery of the first create after reconnect.
        replica.apply(id(1), first).map_err(|e| format!("{e:?}"))?;
    }
    if !corrupt {
        replica
            .apply(id(1), second.clone())
            .map_err(|e| format!("{e:?}"))?;
        if !minimal {
            replica.apply(id(1), second).map_err(|e| format!("{e:?}"))?;
        }
    }
    Ok(replica)
}

fn main() {
    let mut args = env::args().skip(1);
    let seed: u64 = args
        .next()
        .and_then(|value| value.parse().ok())
        .filter(|n| *n > 0)
        .expect("usage: replica SEED [--corrupt] [--minimal]");
    let flags: Vec<String> = args.collect();
    let corrupt = flags.iter().any(|flag| flag == "--corrupt");
    let minimal = flags.iter().any(|flag| flag == "--minimal");
    if flags
        .iter()
        .any(|flag| flag != "--corrupt" && flag != "--minimal")
    {
        eprintln!("usage: replica SEED [--corrupt] [--minimal]");
        std::process::exit(2);
    }
    let healthy = fault_free(seed).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    let recovered = recovered(seed, corrupt, minimal).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    let left = snapshot(&healthy);
    let right = snapshot(&recovered);
    if left != right {
        eprintln!("diverged seed={seed} fault_free={left:?} recovered={right:?}");
        std::process::exit(1);
    }
    println!(
        "replica seed={seed} revision={} items={}",
        left.0,
        left.1.len()
    );
}
