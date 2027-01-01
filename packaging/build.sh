#!/usr/bin/env bash
set -euo pipefail
VERSION=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml","rb"))["package"]["version"])')
export VERSION
if [[ ${GITHUB_REF_TYPE:-} == tag && $GITHUB_REF_NAME != "v$VERSION" ]]; then
    echo "Tag must match Cargo.toml (v$VERSION)" >&2
    exit 1
fi
case $(uname -m) in
    x86_64) export ARCH=amd64 ;;
    aarch64) export ARCH=arm64 ;;
    *) exit 1 ;;
esac
# Build the native distribution binary separately from stable tests and developer builds.
toolchain=nightly-2026-12-26
target=$(rustc +"$toolchain" -vV | sed -n 's/^host: //p')
# Pack relative relocations when the native loader supports DT_RELR.
link_args=()
if [[ $(getconf GNU_LIBC_VERSION || true) =~ ^glibc\ 2\.([0-9]+)$ ]] && (( BASH_REMATCH[1] >= 36 )); then
    link_args+=(-C link-arg=-Wl,-z,pack-relative-relocs)
fi
cargo +"$toolchain" rustc --locked --profile dist --bin apus --target "$target" \
    --target-dir target -Zbuild-std=std,panic_abort -Zbuild-std-features=optimize_for_size -- "${link_args[@]}"
install -Dm755 "target/$target/dist/apus" target/package/apus
mkdir -p dist
for format in deb rpm archlinux; do
    nfpm package -f packaging/nfpm.yaml -p "$format" -t dist/
done
