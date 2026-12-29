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
mkdir -p dist
for format in deb rpm archlinux; do
    nfpm package -f packaging/nfpm.yaml -p "$format" -t dist/
done
