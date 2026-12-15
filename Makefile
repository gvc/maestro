BINDIR ?= $(HOME)/bin

.PHONY: install build

# Agents call the installed binary from their hooks at any moment, so a rename puts the new one in
# place in one step.
install: build
	mkdir -p $(BINDIR)
	cp target/release/maestro $(BINDIR)/.maestro.new
	mv -f $(BINDIR)/.maestro.new $(BINDIR)/maestro

build:
	cargo build --release --locked
