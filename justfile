# Common tasks for zcel. Run `just` to list them.

# Pass recipe arguments through as they were quoted, so paths can hold spaces.
set positional-arguments

# List the recipes
default:
    @just --list --unsorted

# Launch the app, optionally opening a file: `just run book.xlsx`
run *args:
    cargo run -- "$@"

# Launch an optimised build
release *args:
    cargo run --release -- "$@"

# Build every crate
build:
    cargo build --workspace --locked

# Run every crate's tests, optionally only those matching a name: `just test spill`
test *args:
    cargo test --workspace --locked "$@"

# Run one crate's tests: `just test-crate zcel_core spill`
test-crate crate *args:
    cargo test --locked -p "$@"

# Format the code
fmt:
    cargo fmt --all

# Check formatting and lints as CI does, warnings included
lint:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --locked -- -D warnings

# Apply clippy's suggested fixes, then format
fix:
    cargo clippy --workspace --all-targets --fix --allow-dirty -- -D warnings
    cargo fmt --all

# Everything CI checks: formatting, lints, build and tests
ci: lint build test

# Build the API docs and open them
doc:
    cargo doc --workspace --no-deps --open

# Remove build output
clean:
    cargo clean
