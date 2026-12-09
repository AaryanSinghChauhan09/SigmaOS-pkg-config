#!/usr/bin/env bash
# SigmaOS interconnect hook for SigmaOS-pkg-config.
set -euo pipefail
cmd="${1:-status}"
case "$cmd" in
  status) echo "pkg-config: $(command -v pkg-config || echo 'sigmaos build pending')" ;;
  *) echo "usage: tools-sigmaos.sh {status}" >&2; exit 2 ;;
esac
