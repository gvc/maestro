package tui

import (
	"strings"
	"unicode"

	"github.com/charmbracelet/x/ansi"
	"github.com/rivo/uniseg"
)

// input is a one-line text field with a cursor.
type input struct {
	value string
	// pos is the cursor: a byte offset into value, at the start of a
	// grapheme or at the end.
	pos int
	// start is the first grapheme on screen when value is wider than its
	// field. It moves only as far as the cursor needs, so the text holds
	// still while the cursor moves inside the field.
	start int
}

// insert puts s at the cursor and moves the cursor after it.
func (in *input) insert(s string) {
	in.value = in.value[:in.pos] + s + in.value[in.pos:]
	in.pos += len(s)
}

// deleteBack removes the grapheme before the cursor.
func (in *input) deleteBack() {
	p := in.prev()
	in.value = in.value[:p] + in.value[in.pos:]
	in.pos = p
}

// deleteWordBack removes the text from where wordLeft stops to the cursor.
func (in *input) deleteWordBack() {
	end := in.pos
	in.wordLeft()
	in.value = in.value[:in.pos] + in.value[end:]
}

// deleteWordForward removes the text from the cursor to where wordRight
// stops.
func (in *input) deleteWordForward() {
	start := in.pos
	in.wordRight()
	in.value = in.value[:start] + in.value[in.pos:]
	in.pos = start
}

// home moves the cursor to the start of the value.
func (in *input) home() { in.pos = 0 }

// end moves the cursor to the end of the value.
func (in *input) end() { in.pos = len(in.value) }

// left moves the cursor back one grapheme.
func (in *input) left() { in.pos = in.prev() }

// right moves the cursor forward one grapheme.
func (in *input) right() {
	for _, g := range graphemes(in.value) {
		if g.end > in.pos {
			in.pos = g.end
			return
		}
	}
	in.pos = len(in.value)
}

// prev returns the start of the grapheme before the cursor, or 0.
func (in input) prev() int {
	p := 0
	for _, g := range graphemes(in.value) {
		if g.start >= in.pos {
			break
		}
		p = g.start
	}
	return p
}

// wordLeft moves the cursor to the start of the word it is in, else of the
// word before it.
func (in *input) wordLeft() {
	p, off := 0, 0
	for rest, state := in.value, -1; rest != "" && off < in.pos; {
		var w string
		w, rest, state = uniseg.FirstWordInString(rest, state)
		if isWord(w) {
			p = off
		}
		off += len(w)
	}
	in.pos = p
}

// wordRight moves the cursor to the end of the word it is in, else of the
// word after it.
func (in *input) wordRight() {
	off := 0
	for rest, state := in.value, -1; rest != ""; {
		var w string
		w, rest, state = uniseg.FirstWordInString(rest, state)
		off += len(w)
		if off > in.pos && isWord(w) {
			in.pos = off
			return
		}
	}
	in.pos = len(in.value)
}

// isWord reports whether a Unicode word segment is a word: it holds a
// letter or a digit, so spaces and punctuation are skipped.
func isWord(s string) bool {
	return strings.IndexFunc(s, func(r rune) bool { return unicode.IsLetter(r) || unicode.IsDigit(r) }) >= 0
}

// grapheme is one grapheme of a field's value: its byte range and its
// width in columns.
type grapheme struct{ start, end, width int }

// graphemes splits s the way the screen measures it.
func graphemes(s string) []grapheme {
	var gs []grapheme
	for i := 0; i < len(s); {
		c, w := ansi.FirstGraphemeCluster(s[i:], ansi.GraphemeWidth)
		n := max(len(c), 1)
		gs = append(gs, grapheme{i, i + n, w})
		i += n
	}
	return gs
}

// layout fits the field into width columns, with one more column after
// them for the cursor at the end of the text. It returns the text on
// screen, with "…" where text is hidden, the cursor column, and the first
// grapheme on screen: in.start, moved back while the text to the end still
// fits and moved just enough to keep the cursor on screen.
func (in input) layout(width int) (shown string, x, start int) {
	gs := graphemes(in.value)
	n := len(gs)
	cols := make([]int, n+1) // cols[i]: width of the graphemes before i
	c := n                   // the grapheme under the cursor
	for i, g := range gs {
		cols[i+1] = cols[i] + g.width
		if c == n && g.start >= in.pos {
			c = i
		}
	}
	// fits reports whether graphemes s to e fit, with "…" for each hidden side.
	fits := func(s, e int) bool {
		w := cols[e] - cols[s]
		if s > 0 {
			w++
		}
		if e < n {
			w++
		}
		return w <= width
	}

	s := min(in.start, n)
	for s > 0 && fits(s-1, n) {
		s--
	}
	s = min(s, c)
	for s < c && !fits(s, min(c+1, n)) {
		s++
	}
	e := n
	if !fits(s, n) {
		e = s
		for e < n && fits(s, e+1) {
			e++
		}
	}

	byteAt := func(i int) int {
		if i == n {
			return len(in.value)
		}
		return gs[i].start
	}
	shown, x = in.value[byteAt(s):byteAt(e)], cols[c]-cols[s]
	if s > 0 {
		shown, x = ellipsis+shown, x+1
	}
	if e < n {
		shown += ellipsis
	}
	return shown, x, s
}
