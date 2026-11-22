#!/usr/bin/env bash
# OpenScreenTime — start the server container (what the boot unit runs).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# shellcheck source=deploy/lib.sh
source deploy/lib.sh
ost_detect_engine
ost_compose up -d
