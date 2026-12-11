package store

import (
	"bytes"
	"errors"
	"fmt"
	"strings"
	"time"

	"go.yaml.in/yaml/v3"
)

// setField sets a top-level front matter key to a single-line string value.
// Only the key's line (and its indented continuation lines) changes; when the
// key is absent, its line is inserted before the closing "---". Every other
// byte of raw is kept.
func setField(raw []byte, key, value string) ([]byte, error) {
	if strings.ContainsAny(value, "\r\n") {
		return nil, errors.New(key + " must be a single line")
	}
	scalar, err := yamlScalar(value)
	if err != nil {
		return nil, err
	}
	return setScalar(raw, key, scalar)
}

// setTime sets a top-level front matter key to t in RFC 3339, unquoted, the
// way a new task's created line is written.
func setTime(raw []byte, key string, t time.Time) ([]byte, error) {
	return setScalar(raw, key, t.Format(time.RFC3339))
}

// setScalar sets a top-level front matter key to scalar, already encoded
// as YAML, the way setField does.
func setScalar(raw []byte, key, scalar string) ([]byte, error) {
	fmStart, fmEnd, _, err := splitFrontMatter(raw)
	if err != nil {
		return nil, err
	}
	newLine := key + ": " + scalar + "\n"

	start, end := -1, -1
	for off := fmStart; off < fmEnd; {
		next := off + bytes.IndexByte(raw[off:fmEnd], '\n') + 1
		line := raw[off:next]
		switch {
		case start >= 0 && (line[0] == ' ' || line[0] == '\t'):
			end = next // continuation of the key's value
		case start >= 0:
			off = fmEnd // stop scanning
			continue
		case bytes.HasPrefix(line, []byte(key+":")) && strings.ContainsRune(" \t\r\n", rune(line[len(key)+1])):
			// line always ends in '\n', so the byte after the colon exists.
			start, end = off, next
		}
		off = next
	}
	if start < 0 {
		start, end = fmEnd, fmEnd
	}
	out := make([]byte, 0, len(raw)+len(newLine))
	out = append(out, raw[:start]...)
	out = append(out, newLine...)
	out = append(out, raw[end:]...)
	return out, nil
}

// yamlScalar encodes s as a plain or quoted YAML scalar on one line.
func yamlScalar(s string) (string, error) {
	b, err := yaml.Marshal(s)
	if err != nil {
		return "", err
	}
	return strings.TrimSuffix(string(b), "\n"), nil
}

// appendComment appends a comment, dated t, at the end of raw. It adds the
// "## Comments" heading first when the body has none.
func appendComment(raw []byte, t time.Time, text string) ([]byte, error) {
	text = strings.TrimRight(text, " \t\r\n")
	text = strings.TrimLeft(text, "\r\n")
	if strings.TrimSpace(text) == "" {
		return nil, errors.New("comment is empty")
	}
	_, _, bodyStart, err := splitFrontMatter(raw)
	if err != nil {
		return nil, err
	}
	out := append([]byte{}, raw...)
	if len(out) > 0 && out[len(out)-1] != '\n' {
		out = append(out, '\n')
	}
	if !hasCommentsHeading(string(raw[bodyStart:])) {
		out = append(out, "\n"+commentsHeading+"\n"...)
	}
	out = append(out, "\n### "+t.Format(time.RFC3339)+"\n\n"+text+"\n"...)
	return out, nil
}

func hasCommentsHeading(body string) bool {
	found := false
	bodyLines(body, func(line string, outside bool) bool {
		if outside && strings.TrimSpace(line) == commentsHeading && strings.HasPrefix(line, "## ") {
			found = true
			return false
		}
		return true
	})
	return found
}

// setChecked ticks (done) or clears checklist item n, counting from 1 in
// the order Parse lists them. Only the character between the brackets
// changes.
func setChecked(raw []byte, n int, done bool) ([]byte, error) {
	_, _, bodyStart, err := splitFrontMatter(raw)
	if err != nil {
		return nil, err
	}
	off, count, target := bodyStart, 0, -1
	inChecklist := false
	bodyLines(string(raw[bodyStart:]), func(line string, outside bool) bool {
		start := off
		off += len(line) + 1
		if outside && strings.HasPrefix(line, "## ") {
			heading := strings.TrimSpace(line)
			inChecklist = heading == checklistHeading
			return heading != commentsHeading // comments run to the end
		}
		if inChecklist && outside {
			if m := checkItemRE.FindStringSubmatchIndex(line); m != nil {
				if count++; count == n {
					target = start + m[2]
					return false
				}
			}
		}
		return true
	})
	if target < 0 {
		return nil, fmt.Errorf("no checklist item %d: the checklist has %d", n, count)
	}
	mark := byte(' ')
	if done {
		mark = 'x'
	}
	out := append([]byte{}, raw...)
	out[target] = mark
	return out, nil
}
