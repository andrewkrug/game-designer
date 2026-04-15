.PHONY: help all designer runtime build clean check fmt lint test \
        mcp-sprite mcp-music mcp-check setup run run-prompt \
        hooks-install hooks-run package unpackage docker docker-run \
        web web-dev serve studio test-web test-web-headed test-battle

# --- Locations ---
SPRITE_GENERATOR_BIN ?= /Users/andrew.krug/workspace/sprite-generator/target/release/sprite-generator
MUSIC_GENERATOR_BIN  ?= /Users/andrew.krug/workspace/8bit-music-generator/target/release/music-generator

# --- Inputs ---
OUT         ?= dist
DESIGN_FILE ?= design.toml
PROMPT      ?= "A tiny educational side-scroller teaching basic network security"
MAX_ITERS   ?= 30
ARCHIVE     ?= game.tar.gz

DESIGNER := target/release/game-designer

help:
	@echo "Targets:"
	@echo "  make build         Build native designer + wasm runtime (release)"
	@echo "  make designer      Build only the designer (native, apple-silicon)"
	@echo "  make runtime       Build only the runtime (wasm32-unknown-unknown)"
	@echo "  make setup         Interactive wizard → writes $(DESIGN_FILE)"
	@echo "  make run           Build the game using $(DESIGN_FILE) (must exist)"
	@echo "  make run-prompt    Build the game with a one-line PROMPT (skips brief)"
	@echo "  make package       Bundle $(OUT)/ into $(ARCHIVE) (shareable .tar.gz)"
	@echo "  make unpackage     Extract ARCHIVE=... into $(OUT)/"
	@echo "  make mcp-check     Verify both MCP binaries exist"
	@echo "  make mcp-sprite    Run sprite-generator MCP in foreground (stdio debug)"
	@echo "  make mcp-music     Run music-generator MCP in foreground (stdio debug)"
	@echo "  make mcp-build     (Re)build both MCP servers"
	@echo "  make check         fmt + clippy + test"
	@echo "  make web           Build the Vue frontend (web/dist)"
	@echo "  make web-dev       Run Vite dev server (requires 'make serve' in another terminal)"
	@echo "  make serve         Build web + designer, then launch the chat UI on :4321"
	@echo "  make studio        Alias for 'make serve'"
	@echo "  make docker        Build a self-contained Docker image (no host Rust needed)"
	@echo "  make docker-run    Run the designer in Docker with ./dist mounted"
	@echo "  make test-battle   Live journey test: design & build 'battle-sandwich' (headed, ~5-10 min)"
	@echo "  make hooks-install Install pre-commit hooks (rustfmt + trufflehog)"
	@echo "  make hooks-run     Run hooks against all files"
	@echo "  make clean         Remove target/ and $(OUT)/"
	@echo ""
	@echo "Env: ANTHROPIC_API_KEY (or ~/.config/game-designer.toml)"
	@echo "     GEMINI_API_KEY    (or ~/.config/{sprite,music}-generator.toml)"

all: build

build: designer runtime

designer:
	cargo build --release -p game-designer

runtime:
	@command -v rustup >/dev/null 2>&1 || { \
	  echo ""; \
	  echo "ERROR: 'rustup' is not installed, but is required to add the"; \
	  echo "       wasm32-unknown-unknown target. Your current toolchain"; \
	  echo "       ($(shell which rustc 2>/dev/null)) is from Homebrew and"; \
	  echo "       cannot manage targets."; \
	  echo ""; \
	  echo "       Install rustup with:"; \
	  echo ""; \
	  echo "         brew uninstall --ignore-dependencies rust   # if present"; \
	  echo "         curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"; \
	  echo "         source \$$HOME/.cargo/env"; \
	  echo ""; \
	  echo "       Then re-run: make runtime"; \
	  exit 1; \
	}
	rustup target add wasm32-unknown-unknown
	cargo build --release -p game-runtime --target wasm32-unknown-unknown

$(DESIGNER):
	$(MAKE) designer

setup: $(DESIGNER)
	$(DESIGNER) setup $(DESIGN_FILE)

run: $(DESIGNER)
	@test -f $(DESIGN_FILE) || { echo "Missing $(DESIGN_FILE). Run 'make setup' first, or use 'make run-prompt'."; exit 1; }
	$(DESIGNER) run --design-file $(DESIGN_FILE) --out $(OUT) \
		--sprite-bin $(SPRITE_GENERATOR_BIN) \
		--music-bin  $(MUSIC_GENERATOR_BIN) \
		--max-iterations $(MAX_ITERS)

package: $(DESIGNER)
	$(DESIGNER) package --dir $(OUT) --archive $(ARCHIVE)

unpackage: $(DESIGNER)
	@test -n "$(ARCHIVE)" || { echo "set ARCHIVE=path.tar.gz"; exit 1; }
	$(DESIGNER) unpackage $(ARCHIVE) --out $(OUT)

run-prompt: $(DESIGNER)
	$(DESIGNER) run --prompt $(PROMPT) --out $(OUT) \
		--sprite-bin $(SPRITE_GENERATOR_BIN) \
		--music-bin  $(MUSIC_GENERATOR_BIN) \
		--max-iterations $(MAX_ITERS)

# --- MCP servers (they normally spawn as child processes of the designer;
#     these targets are for building and manual smoke-testing) ---
mcp-check:
	@test -x $(SPRITE_GENERATOR_BIN) || { echo "missing: $(SPRITE_GENERATOR_BIN)"; exit 1; }
	@test -x $(MUSIC_GENERATOR_BIN)  || { echo "missing: $(MUSIC_GENERATOR_BIN)";  exit 1; }
	@echo "ok: both MCP binaries present"

mcp-build:
	cargo build --release --manifest-path /Users/andrew.krug/workspace/sprite-generator/Cargo.toml
	cargo build --release --manifest-path /Users/andrew.krug/workspace/8bit-music-generator/Cargo.toml

mcp-sprite:
	$(SPRITE_GENERATOR_BIN)

mcp-music:
	$(MUSIC_GENERATOR_BIN)

hooks-install:
	pre-commit install

hooks-run:
	pre-commit run --all-files

fmt:
	cargo fmt --all

lint:
	cargo clippy --all-targets -- -D warnings

test:
	cargo test --workspace

check: fmt lint test

IMAGE ?= game-designer:latest
PORT  ?= 4321

web:
	cd web && (test -d node_modules || npm install) && npm run build

web-dev:
	cd web && (test -d node_modules || npm install) && npm run dev

serve: web
	cargo build --release -p game-designer
	$(DESIGNER) serve --port $(PORT) \
		--sprite-bin $(SPRITE_GENERATOR_BIN) \
		--music-bin  $(MUSIC_GENERATOR_BIN)

chat: designer
	$(DESIGNER) chat --out $(OUT) \
		--sprite-bin $(SPRITE_GENERATOR_BIN) \
		--music-bin  $(MUSIC_GENERATOR_BIN)

studio: serve

test-web:
	cd web && (test -d node_modules || npm install)
	cd web && npx playwright install chromium
	cd web && npm test

test-web-headed:
	cd web && (test -d node_modules || npm install) && npx playwright install chromium
	cd web && npm run test:headed

# Long-running LIVE journey that designs, iterates, and builds a full game
# called battle-sandwich. Uses real Anthropic + Gemini APIs. Run headed so
# you can watch the agent collaborate.
test-battle:
	cd web && (test -d node_modules || npm install) && npx playwright install chromium
	cd web && npm run test:battle

docker:
	docker build -t $(IMAGE) .

docker-run:
	@test -n "$$ANTHROPIC_API_KEY" || { echo "export ANTHROPIC_API_KEY first"; exit 1; }
	@test -n "$$GEMINI_API_KEY"    || { echo "export GEMINI_API_KEY first";    exit 1; }
	mkdir -p $(OUT)
	docker run --rm -it \
		-e ANTHROPIC_API_KEY -e GEMINI_API_KEY \
		-v "$$PWD/$(OUT):/out" \
		$(IMAGE) run --prompt $(PROMPT) --out /out

# Quick rebuild: compile runtime + designer, re-run build pipeline on
# existing dist/ assets (JPEG→PNG, bg removal, SFX trim), copy latest
# runtime.wasm, save to library. No API calls.
rebuild: build
	$(DESIGNER) rebuild --out $(OUT)

# Rebuild + play in one step
replay: rebuild play

# Play the built game directly from dist/ without the full designer server.
# Spins up a lightweight Python HTTP server and opens the browser.
play:
	@test -f $(OUT)/runtime.wasm || { echo "No built game in $(OUT)/. Run 'make build' first, or 'make serve' to design one."; exit 1; }
	@echo "\n  Playing from $(OUT)/  →  http://127.0.0.1:8080\n"
	@open http://127.0.0.1:8080 2>/dev/null || true
	@cd $(OUT) && python3 -m http.server 8080

clean:
	cargo clean
	rm -rf $(OUT)
