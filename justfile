# List the recipes.
default:
    @just --list

# Everything CI checks: format, lint, tests, the MSRV build, dependencies and workflows.
check: lint test
    cargo fmt --all --check
    cargo +1.88 check --locked
    cargo deny --locked check
    zizmor .github/workflows

# Format the code.
fmt:
    cargo fmt --all

# Lint and type-check.
lint:
    cargo clippy --workspace --all-targets --all-features --locked -- -D warnings

# Run every test. The byte-for-byte comparisons use GNU cat when it is installed (`gcat` from
# Homebrew's coreutils), BSD cat otherwise.
test:
    cargo nextest run --workspace --all-features --locked --no-tests=pass
    cargo test --doc --workspace --all-features --locked

# Run the tests in Linux against GNU cat (needs Docker).
test-gnu:
    docker run --rm -v "$PWD":/src:ro -e CARGO_TARGET_DIR=/tmp/target -w /src rust:latest \
        cargo test --locked

# Record the README's demo in Catppuccin Mocha and Latte (needs vhs).
demo:
    cargo build --release --locked
    vhs demo/dark.tape
    vhs demo/light.tape
