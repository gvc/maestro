//! Anthropic's API list prices.

use super::Call;

/// What a model costs, in US dollars per million tokens.
#[derive(Clone, Copy)]
struct Price {
    input: f64,
    output: f64,
    cache_write_5m: f64,
    cache_write_1h: f64,
    cache_read: f64,
}

const fn price(
    input: f64,
    output: f64,
    cache_write_5m: f64,
    cache_write_1h: f64,
    cache_read: f64,
) -> Price {
    Price {
        input,
        output,
        cache_write_5m,
        cache_write_1h,
        cache_read,
    }
}

/// Returns Anthropic's API list price of a model as of 2026-11, by model ID. A 5-minute cache
/// write costs 1.25 times the input price, a 1-hour one twice the input price. Cache reads differ
/// by model.
fn list_price(model: &str) -> Option<Price> {
    Some(match model {
        "claude-fable-5-2" => price(8.0, 40.0, 10.0, 16.0, 0.20),
        "claude-mythos-5-2" => price(8.0, 40.0, 10.0, 16.0, 0.20),
        "claude-fable-5-1" => price(10.0, 50.0, 12.5, 20.0, 0.25),
        "claude-mythos-5-1" => price(10.0, 50.0, 12.5, 20.0, 0.25),
        "claude-fable-5" => price(10.0, 50.0, 12.5, 20.0, 1.0),
        "claude-mythos-5" => price(10.0, 50.0, 12.5, 20.0, 1.0),
        "claude-opus-5-5" => price(4.0, 20.0, 5.0, 8.0, 0.20),
        "claude-opus-5" => price(5.0, 25.0, 6.25, 10.0, 0.50),
        "claude-opus-4-8" => price(5.0, 25.0, 6.25, 10.0, 0.50),
        "claude-opus-4-7" => price(5.0, 25.0, 6.25, 10.0, 0.50),
        "claude-opus-4-6" => price(5.0, 25.0, 6.25, 10.0, 0.50),
        "claude-sonnet-5-5" => price(2.0, 10.0, 2.5, 4.0, 0.10),
        "claude-sonnet-5" => price(2.0, 10.0, 2.5, 4.0, 0.20),
        "claude-sonnet-4-6" => price(3.0, 15.0, 3.75, 6.0, 0.30),
        "claude-haiku-5-5" => price(0.10, 0.50, 0.125, 0.20, 0.01),
        "claude-haiku-4-5" => price(1.0, 5.0, 1.25, 2.0, 0.10),
        _ => return None,
    })
}

/// Claude Haiku 5.5 costs [`HAIKU_LONG`] for a request whose prompt holds more than
/// [`HAIKU_LONG_PROMPT`] tokens.
const HAIKU_MODEL: &str = "claude-haiku-5-5";
const HAIKU_LONG_PROMPT: i64 = 100_000;
const HAIKU_LONG: Price = price(0.50, 2.50, 0.625, 1.0, 0.05);

/// How many times the standard rates fast mode costs.
const FAST_FACTOR: f64 = 2.0;

/// The price of one web search: $10 per 1,000.
const WEB_SEARCH_PRICE: f64 = 0.01;

/// Returns `model` without the date that ends a model ID naming a snapshot, as in
/// `claude-haiku-4-5-20251001`.
fn without_date(model: &str) -> &str {
    match model.rsplit_once('-') {
        Some((name, date)) if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => model,
    }
}

impl Call {
    /// Returns the price of the call in US dollars, and whether maestro has a price for its
    /// model. Without one, the cost holds the web searches alone.
    pub(super) fn cost(&self) -> (f64, bool) {
        let searches = self.web_searches as f64 * WEB_SEARCH_PRICE;
        let model = without_date(&self.model);
        let Some(mut p) = list_price(model) else {
            return (searches, false);
        };
        let prompt = self.input + self.cache_write_5m + self.cache_write_1h + self.cache_read;
        if model == HAIKU_MODEL && prompt > HAIKU_LONG_PROMPT {
            p = HAIKU_LONG;
        }
        let mut tokens = self.input as f64 * p.input
            + self.output as f64 * p.output
            + self.cache_write_5m as f64 * p.cache_write_5m
            + self.cache_write_1h as f64 * p.cache_write_1h
            + self.cache_read as f64 * p.cache_read;
        if self.speed == "fast" {
            tokens *= FAST_FACTOR;
        }
        (searches + tokens / 1e6, true)
    }
}
