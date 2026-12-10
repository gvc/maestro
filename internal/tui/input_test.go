package tui

import (
	"slices"
	"testing"
)

func TestInputMovesByGrapheme(t *testing.T) {
	in := input{value: "café👍🏽!"}
	in.pos = len(in.value)
	var got []int
	for range 7 {
		in.left()
		got = append(got, in.pos)
	}
	// ! then the thumb with its skin tone, é, f, a, c, and the start again.
	if want := []int{13, 5, 3, 2, 1, 0, 0}; !slices.Equal(got, want) {
		t.Errorf("left stops at %v, want %v", got, want)
	}
	got = nil
	for range 7 {
		in.right()
		got = append(got, in.pos)
	}
	if want := []int{1, 2, 3, 5, 13, 14, 14}; !slices.Equal(got, want) {
		t.Errorf("right stops at %v, want %v", got, want)
	}
	in.pos = 13
	in.deleteBack()
	in.insert("s")
	if in.value != "cafés!" || in.pos != 6 {
		t.Errorf("after backspace and insert: %q at %d", in.value, in.pos)
	}
}

func TestInputMovesByWord(t *testing.T) {
	const s = "fix the login-redirect (MAE-1)  don't stop"
	in := input{value: s, pos: len(s)}
	var got []int
	for range 11 {
		in.wordLeft()
		got = append(got, in.pos)
	}
	// stop, don't, 1, MAE, redirect, login, the, fix, then the start again.
	if want := []int{38, 32, 28, 24, 14, 8, 4, 0, 0, 0, 0}; !slices.Equal(got, want) {
		t.Errorf("wordLeft stops at %v, want %v", got, want)
	}
	got = nil
	for range 10 {
		in.wordRight()
		got = append(got, in.pos)
	}
	if want := []int{3, 7, 13, 22, 27, 29, 37, 42, 42, 42}; !slices.Equal(got, want) {
		t.Errorf("wordRight stops at %v, want %v", got, want)
	}
	in = input{value: "  ...  ", pos: 3}
	if in.wordLeft(); in.pos != 0 {
		t.Errorf("wordLeft with no word: %d", in.pos)
	}
	if in.wordRight(); in.pos != len(in.value) {
		t.Errorf("wordRight with no word: %d", in.pos)
	}
}

func TestInputDeletesByWord(t *testing.T) {
	const s = "fix the login-redirect (MAE-1)"
	in := input{value: s, pos: len(s)}
	var got []string
	for range 7 {
		in.deleteWordBack()
		if in.pos != len(in.value) {
			t.Errorf("deleteWordBack left the cursor at %d in %q", in.pos, in.value)
		}
		got = append(got, in.value)
	}
	// The punctuation after a word goes with it.
	want := []string{"fix the login-redirect (MAE-", "fix the login-redirect (", "fix the login-", "fix the ", "fix ", "", ""}
	if !slices.Equal(got, want) {
		t.Errorf("deleteWordBack leaves %q,\nwant %q", got, want)
	}

	in, got = input{value: s}, nil
	for range 7 {
		in.deleteWordForward()
		if in.pos != 0 {
			t.Errorf("deleteWordForward moved the cursor to %d in %q", in.pos, in.value)
		}
		got = append(got, in.value)
	}
	// With no word left, the rest goes.
	want = []string{" the login-redirect (MAE-1)", " login-redirect (MAE-1)", "-redirect (MAE-1)", " (MAE-1)", "-1)", ")", ""}
	if !slices.Equal(got, want) {
		t.Errorf("deleteWordForward leaves %q,\nwant %q", got, want)
	}

	// Inside a word, each delete takes its part on one side of the cursor.
	in = input{value: "naïve café", pos: 2}
	if in.deleteWordBack(); in.value != "ïve café" || in.pos != 0 {
		t.Errorf("deleteWordBack inside a word: %q at %d", in.value, in.pos)
	}
	in = input{value: "naïve café", pos: 2}
	if in.deleteWordForward(); in.value != "na café" || in.pos != 2 {
		t.Errorf("deleteWordForward inside a word: %q at %d", in.value, in.pos)
	}
}

func TestInputHomeAndEnd(t *testing.T) {
	in := input{value: "naïve café", pos: 2}
	if in.end(); in.pos != len(in.value) {
		t.Errorf("end: %d", in.pos)
	}
	if in.home(); in.pos != 0 {
		t.Errorf("home: %d", in.pos)
	}
}

func TestInputLayout(t *testing.T) {
	tests := []struct {
		name     string
		in       input
		width    int
		shown    string
		x, start int
	}{
		{"fits", input{value: "hello", pos: 2}, 10, "hello", 2, 0},
		{"empty", input{}, 10, "", 0, 0},
		{"end of a long value", input{value: "abcdefghij", pos: 10}, 5, "…ghij", 5, 6},
		{"start of a long value", input{value: "abcdefghij", pos: 0, start: 6}, 5, "abcd…", 0, 0},
		{"cursor inside the window", input{value: "abcdefghij", pos: 3}, 5, "abcd…", 3, 0},
		{"cursor past the window", input{value: "abcdefghij", pos: 4}, 5, "…cde…", 3, 2},
		{"cursor back inside the window", input{value: "abcdefghij", pos: 3, start: 2}, 5, "…cde…", 2, 2},
		{"cursor before the window", input{value: "abcdefghij", pos: 1, start: 2}, 5, "…bcd…", 1, 1},
		{"value shrank", input{value: "abcdefgh", pos: 8, start: 6}, 10, "abcdefgh", 8, 0},
		{"wide", input{value: "日本語テキスト", pos: 21}, 6, "…スト", 5, 5},
		{"wide cursor", input{value: "日本語テキスト", pos: 3}, 6, "日本…", 2, 0},
	}
	for _, tt := range tests {
		shown, x, start := tt.in.layout(tt.width)
		if shown != tt.shown || x != tt.x || start != tt.start {
			t.Errorf("%s: layout = %q, %d, %d; want %q, %d, %d", tt.name, shown, x, start, tt.shown, tt.x, tt.start)
		}
	}
}
