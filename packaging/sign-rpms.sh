#!/usr/bin/env bash
# Sign locally built RPM / SRPM files with your personal GPG key.
# Note: packages built in Fedora Copr are automatically signed by Copr's
# per-project GPG key; use this script for local builds or GitHub Releases.
set -euo pipefail

GPG_KEY="${AUTHFACE_GPG_KEY:-3457E8216109BA06A7D9A9BF6816AC0A46818D7D}"

if [ "$#" -lt 1 ]; then
    echo "Usage: $0 <file.rpm|file.src.rpm> [...]" >&2
    exit 1
fi

if ! command -v rpmsign >/dev/null 2>&1; then
    echo "Error: rpmsign not found. Install it with: sudo dnf install rpm-sign" >&2
    exit 1
fi

rpmsign --define "%_signature gpg" \
        --define "%_gpg_name ${GPG_KEY}" \
        --addsign "$@"

rpm --checksig "$@"
