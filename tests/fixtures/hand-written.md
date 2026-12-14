---
title: "Fix: login redirect loses the query"
status: todo
project: maestro
created: 2026-12-01T09:30:00-03:00
label: Bug   # extra keys stay untouched
---

The login page drops `?next=` when it redirects.
Keep  the   spacing  of this line.

```md
## Not a heading inside a fence
```

## Checklist

- [ ] Reproduce with a test
- [x] Find the redirect handler
* [X] Star bullets count too

## Notes

Free text the user wrote by hand.
- [ ] not a checklist item: wrong section

## Comments

### 2026-12-02T10:00:00-03:00

Started looking at `auth/redirect.go`.

### 2026-12-03T11:15:00-03:00

Opened a PR.

## Summary written by the agent

Still part of the second comment.
