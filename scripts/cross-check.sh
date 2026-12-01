#!/usr/bin/env bash
# Cross-compilation check: `cargo check` (no linking) of the whole workspace,
# tests included, for Windows and macOS from a Linux (or any) host.
#
# Usage:
#   scripts/cross-check.sh                 # check all targets below
#   scripts/cross-check.sh <target>...     # check only these targets
#   scripts/cross-check.sh --test-windows  # also build the tests for
#                                          # x86_64-pc-windows-gnu and run them under wine
#
# Requirements:
#   - rustup (the script adds missing targets with `rustup target add`).
#   - Nothing else for `cargo check`: no dependency compiles C code, so no
#     target needs a C compiler or the Windows/macOS SDKs. If one ever does,
#     the MSVC target needs cargo-xwin (`cargo install cargo-xwin`, then run
#     with MARCH_XWIN=1 to use `cargo xwin check`) and the macOS targets an
#     osxcross toolchain.
#   - --test-windows only: mingw-w64 (`x86_64-w64-mingw32-gcc`; Arch package
#     mingw-w64-gcc) to link, and wine to run. The tests use a private wine
#     prefix in target/wineprefix (set WINEPREFIX to override).
#
# Warnings are errors (RUSTFLAGS=-Dwarnings).
set -euo pipefail

cd "$(dirname "$0")/.."

ALL_TARGETS=(
    x86_64-pc-windows-gnu
    x86_64-pc-windows-msvc
    aarch64-apple-darwin
    x86_64-apple-darwin
)

test_windows=0
targets=()
for arg in "$@"; do
    case "$arg" in
        --test-windows) test_windows=1 ;;
        -h | --help)
            sed -n '2,22p' "$0"
            exit 0
            ;;
        *) targets+=("$arg") ;;
    esac
done
if [ ${#targets[@]} -eq 0 ]; then
    targets=("${ALL_TARGETS[@]}")
fi
if [ "$test_windows" = 1 ]; then
    targets+=(x86_64-pc-windows-gnu)
fi

installed=$(rustup target list --installed)
for t in "${targets[@]}"; do
    if ! grep -qx "$t" <<<"$installed"; then
        echo "==> rustup target add $t"
        rustup target add "$t"
        installed=$(rustup target list --installed)
    fi
done

export RUSTFLAGS="${RUSTFLAGS:-} -Dwarnings"
failed=()
checked=()
for t in "${targets[@]}"; do
    # The same target can appear twice (--test-windows); check it once.
    case " ${checked[*]-} " in *" $t "*) continue ;; esac
    checked+=("$t")
    echo "==> cargo check --target $t"
    if [ "${MARCH_XWIN:-0}" = 1 ] && [[ "$t" == *-msvc ]]; then
        cmd=(cargo xwin check --workspace --all-targets --target "$t")
    else
        cmd=(cargo check --workspace --all-targets --target "$t")
    fi
    if ! "${cmd[@]}"; then
        failed+=("$t")
    fi
done

if [ "$test_windows" = 1 ]; then
    if ! command -v x86_64-w64-mingw32-gcc >/dev/null || ! command -v wine >/dev/null; then
        echo "error: --test-windows needs x86_64-w64-mingw32-gcc (mingw-w64-gcc) and wine" >&2
        failed+=("windows tests (mingw-w64 or wine missing)")
    else
        echo "==> cargo test --target x86_64-pc-windows-gnu (under wine)"
        export WINEDEBUG="${WINEDEBUG:--all}"
        export WINEPREFIX="${WINEPREFIX:-$PWD/target/wineprefix}"
        # insta cannot run the (Linux) cargo from inside wine to find the
        # workspace root, and must not write .snap.new files there.
        export INSTA_WORKSPACE_ROOT="$PWD" INSTA_UPDATE=no
        # No debug info: the test binaries are about 10 GB with it.
        if ! CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=wine CARGO_PROFILE_DEV_DEBUG=0 \
            cargo test --workspace --no-fail-fast --target x86_64-pc-windows-gnu; then
            failed+=("windows tests")
        fi
    fi
fi

if [ ${#failed[@]} -ne 0 ]; then
    echo "FAILED: ${failed[*]}" >&2
    exit 1
fi
echo "OK: ${checked[*]}"
