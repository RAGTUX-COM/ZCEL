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

# Build zcel.app (macOS) in target/release/bundle, ad-hoc signed: `just bundle --zip` or `--dmg` also packs it
bundle *args:
    tools/bundle/macos.sh "$@"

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

# Drive Excel for Mac as the oracle: `just oracle open book.xlsx`, `dump`, `resave`, `quit`
oracle *args:
    tools/oracle/oracle "$@"

# Rebuild the fixture corpus: seed it with rust_xlsxwriter, then save every seed through Excel
fixtures dir="crates/zcel_io/tests/fixtures/corpus":
    cargo run -q -p zcel_io --example make_fixtures -- "{{dir}}"
    for f in "{{dir}}"/*.xlsx "{{dir}}"/*.xlsm; do tools/oracle/oracle resave "$f" > /dev/null && echo "resaved $f"; done
    tools/oracle/oracle quit

# Compare zcel's results with the values Excel saved: `just compare file.xlsx...` (default: the corpus)
compare *args="crates/zcel_io/tests/fixtures/corpus/*.xls*":
    cargo run -q -p zcel_io --example compare_cached -- {{args}}

# Load files and print what zcel could not keep or understand: `just load-report file.xlsx...`
load-report *args="crates/zcel_io/tests/fixtures/corpus/*.xls*":
    cargo run -q -p zcel_io --example load_report -- {{args}}

# Run the benchmarks, optionally only those matching a name: `just bench lookup`
bench *args:
    cargo bench -p zcel_io -- "$@"

# Check the performance budget (open, edit, scroll, save a million cells); fails when it is missed
perf-check:
    cargo run -q --release -p zcel_io --example perf_check

# Build the API docs and open them
doc:
    cargo doc --workspace --no-deps --open

# Remove build output
clean:
    cargo clean

# Save a file through zcel, with optional edits, to check it in Excel: `just resave in.xlsx out.xlsx rename=Old:New add=Name delete=Name set=Sheet!A1:text note=Sheet!A1:text`
resave *args:
    cargo run -q -p zcel_io --example resave -- "$@"
