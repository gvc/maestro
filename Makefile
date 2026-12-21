BINDIR ?= $(HOME)/bin
APPDIR ?= $(HOME)/Applications
# cargo builds into CARGO_TARGET_DIR when it is set, so install copies the binary from there.
TARGET_DIR := $(or $(CARGO_TARGET_DIR),target)

LINK_APP := $(APPDIR)/Maestro Link.app
LSREGISTER := /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

.PHONY: install build web install-link

# Agents call the installed binary from their hooks at any moment, so a rename puts the new one in
# place in one step.
install: build
	mkdir -p $(BINDIR)
	cp $(TARGET_DIR)/release/maestro $(BINDIR)/.maestro.new
	mv -f $(BINDIR)/.maestro.new $(BINDIR)/maestro
	@if [ "$$(uname)" = Darwin ]; then $(MAKE) install-link; fi

# The binary holds the web app of `maestro web`, so the app is built first.
build: web
	cargo build --release --locked

web:
	cd web && pnpm install --frozen-lockfile && pnpm build

# Registers the maestro:// URL scheme (macOS only). macOS hands a URL to an app as an Apple Event,
# so the handler is an AppleScript app. It runs `maestro open <URL>` in a login shell, which sets
# what the login profile exports, such as MAESTRO_HOME, and then brings the Rex app to the front.
# AppleScript sends an error in this handler back to the sender, where nobody sees it, so the app
# shows the error itself. LSUIElement keeps the app out of the Dock. osacompile replaces an existing
# app and `defaults write` sets the same keys again, so it is safe to run twice.
#
# To test a link, open it from a clean environment: `env -i HOME="$HOME" /usr/bin/open <URL>`. `open`
# passes its environment to the app, so from a Rex pane the app gets a PATH that other apps lack.
install-link:
	mkdir -p "$(APPDIR)"
	osacompile -o "$(LINK_APP)" -e 'on open location theURL' \
		-e 'try' \
		-e 'do shell script "/bin/zsh -lc " & quoted form of (quoted form of "$(abspath $(BINDIR))/maestro" & " open " & quoted form of theURL)' \
		-e 'do shell script "/usr/bin/open -b com.superlogical.rex"' \
		-e 'on error problem' \
		-e 'activate' \
		-e 'display alert "Cannot open " & theURL message problem' \
		-e 'end try' \
		-e 'end open location'
	defaults write "$(LINK_APP)/Contents/Info" CFBundleIdentifier dev.maestro.link
	defaults write "$(LINK_APP)/Contents/Info" LSUIElement -bool true
	defaults write "$(LINK_APP)/Contents/Info" CFBundleURLTypes -array \
		'<dict><key>CFBundleURLName</key><string>dev.maestro.link</string><key>CFBundleURLSchemes</key><array><string>maestro</string></array></dict>'
	codesign --force --sign - "$(LINK_APP)"
	$(LSREGISTER) -f "$(LINK_APP)"
