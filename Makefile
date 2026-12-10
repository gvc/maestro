BINDIR ?= $(HOME)/bin

.PHONY: install build

install:
	go build -o $(BINDIR)/maestro ./cmd/maestro

build:
	go build ./...
