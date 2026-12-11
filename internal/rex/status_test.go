package rex

import (
	"bytes"
	"testing"
)

func TestReportApp(t *testing.T) {
	var out bytes.Buffer
	if err := ReportApp(&out, "claude"); err != nil {
		t.Fatal(err)
	}
	if got, want := out.String(), "\x1b]7501;state=idle:app=claude\x1b\\"; got != want {
		t.Fatalf("got %q, want %q", got, want)
	}
}

func TestReportAppRejectsBadName(t *testing.T) {
	for _, app := range []string{"", "claude code", "a:b", "a;b", "0123456789012345678901234567890123"} {
		var out bytes.Buffer
		if err := ReportApp(&out, app); err == nil {
			t.Errorf("ReportApp(%q): no error", app)
		}
		if out.Len() != 0 {
			t.Errorf("ReportApp(%q) wrote %q", app, out.String())
		}
	}
}

func TestClearStatus(t *testing.T) {
	var out bytes.Buffer
	if err := ClearStatus(&out); err != nil {
		t.Fatal(err)
	}
	if got, want := out.String(), "\x1b]7501;state=clear\x1b\\"; got != want {
		t.Fatalf("got %q, want %q", got, want)
	}
}
