//! Port of `internal/usage/price_test.go`.

use super::*;
use crate::usage::Call;

fn call(model: &str) -> Call {
    Call {
        model: model.into(),
        ..Call::default()
    }
}

// go: internal/usage TestCallCost
#[test]
fn test_call_cost() {
    const M: i64 = 1_000_000;
    let cases = [
        (
            "every kind of token",
            Call {
                input: M,
                output: M,
                cache_write_5m: M,
                cache_write_1h: M,
                cache_read: M,
                ..call("claude-sonnet-5-5")
            },
            2.0 + 10.0 + 2.5 + 4.0 + 0.10,
            true,
        ),
        (
            "web searches",
            Call {
                output: M,
                web_searches: 3,
                ..call(OPUS)
            },
            20.0 + 0.03,
            true,
        ),
        (
            "snapshot date in the model ID",
            Call {
                input: M,
                ..call("claude-haiku-4-5-20251001")
            },
            1.0,
            true,
        ),
        (
            "fast mode",
            Call {
                speed: "fast".into(),
                input: M,
                output: M,
                ..call(OPUS)
            },
            8.0 + 40.0,
            true,
        ),
        (
            "Haiku 5.5 prompt up to 100K tokens",
            Call {
                input: 50_000,
                cache_read: 50_000,
                output: M,
                ..call("claude-haiku-5-5")
            },
            0.05 * 0.10 + 0.05 * 0.01 + 0.50,
            true,
        ),
        (
            "Haiku 5.5 prompt over 100K tokens",
            Call {
                input: 50_000,
                cache_read: 50_001,
                output: M,
                ..call("claude-haiku-5-5")
            },
            0.05 * 0.50 + 0.050001 * 0.05 + 2.50,
            true,
        ),
        (
            "unknown model: web searches only",
            Call {
                input: M,
                web_searches: 2,
                ..call("claude-future-9")
            },
            0.02,
            false,
        ),
    ];
    for (name, c, want, priced) in cases {
        let (got, known) = c.cost();
        assert!((got - want).abs() < 1e-9, "{name}: cost = {got}");
        assert_eq!(known, priced, "{name}");
    }
}

// A model without a price shows in Unpriced; its tokens still count.
// go: internal/usage TestReadListsUnpricedModels
#[test]
fn test_read_lists_unpriced_models() {
    let cfg = tempfile::tempdir().unwrap();
    let five = Tokens {
        input: 5,
        ..Tokens::default()
    };
    let out = Tokens {
        output: 1_000_000,
        ..Tokens::default()
    };
    write(
        &cfg,
        "p/s1.jsonl",
        &[
            assistant("s1", REPO, "m1", "q1", "claude-future-9", five),
            assistant("s1", REPO, "m2", "q2", "claude-alpha-1", five),
            assistant("s1", REPO, "m3", "q3", OPUS, out),
        ],
    );
    let rep = read(&Reader::default(), path_of(&cfg), &[REPO]);
    let u = &rep.dirs[REPO];
    assert_eq!(u.input, 10);
    assert!((u.cost - 20.0).abs() < 1e-9, "{}", u.cost);
    assert_eq!(u.unpriced, ["claude-alpha-1", "claude-future-9"]);
}
