package usage

import "regexp"

// price is what a model costs, in US dollars per million tokens.
type price struct {
	input, output, cacheWrite5m, cacheWrite1h, cacheRead float64
}

// prices are Anthropic's API list prices as of 2026-11, by model ID. A
// 5-minute cache write costs 1.25 times the input price, a 1-hour one twice
// the input price. Cache reads differ by model.
var prices = map[string]price{
	"claude-fable-5-2":  {8, 40, 10, 16, 0.20},
	"claude-mythos-5-2": {8, 40, 10, 16, 0.20},
	"claude-fable-5-1":  {10, 50, 12.5, 20, 0.25},
	"claude-mythos-5-1": {10, 50, 12.5, 20, 0.25},
	"claude-fable-5":    {10, 50, 12.5, 20, 1},
	"claude-mythos-5":   {10, 50, 12.5, 20, 1},
	"claude-opus-5-5":   {4, 20, 5, 8, 0.20},
	"claude-opus-5":     {5, 25, 6.25, 10, 0.50},
	"claude-opus-4-8":   {5, 25, 6.25, 10, 0.50},
	"claude-opus-4-7":   {5, 25, 6.25, 10, 0.50},
	"claude-opus-4-6":   {5, 25, 6.25, 10, 0.50},
	"claude-sonnet-5-5": {2, 10, 2.5, 4, 0.10},
	"claude-sonnet-5":   {2, 10, 2.5, 4, 0.20},
	"claude-sonnet-4-6": {3, 15, 3.75, 6, 0.30},
	"claude-haiku-5-5":  {0.10, 0.50, 0.125, 0.20, 0.01},
	"claude-haiku-4-5":  {1, 5, 1.25, 2, 0.10},
}

// Claude Haiku 5.5 costs haikuLong for a request whose prompt holds more
// than haikuLongPrompt tokens.
const (
	haikuModel      = "claude-haiku-5-5"
	haikuLongPrompt = 100_000
)

var haikuLong = price{0.50, 2.50, 0.625, 1, 0.05}

// fastFactor is how many times the standard rates fast mode costs.
const fastFactor = 2

// webSearchPrice is the price of one web search: $10 per 1,000.
const webSearchPrice = 0.01

// dateSuffix ends a model ID that names a snapshot, as in
// claude-haiku-4-5-20251001.
var dateSuffix = regexp.MustCompile(`-\d{8}$`)

// cost returns the price of c in US dollars. priced is false when maestro
// has no price for c's model: cost then holds the web searches alone.
func (c call) cost() (cost float64, priced bool) {
	cost = float64(c.webSearches) * webSearchPrice
	model := dateSuffix.ReplaceAllString(c.model, "")
	p, ok := prices[model]
	if !ok {
		return cost, false
	}
	if model == haikuModel && c.input+c.cacheWrite5m+c.cacheWrite1h+c.cacheRead > haikuLongPrompt {
		p = haikuLong
	}
	tokens := float64(c.input)*p.input + float64(c.output)*p.output +
		float64(c.cacheWrite5m)*p.cacheWrite5m + float64(c.cacheWrite1h)*p.cacheWrite1h +
		float64(c.cacheRead)*p.cacheRead
	if c.speed == "fast" {
		tokens *= fastFactor
	}
	return cost + tokens/1e6, true
}
