#!/usr/bin/env bash
set -euo pipefail

project_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)

# Keep feature-matrix scheduler slots inside the checkout's assigned target
# directory when no pool root was configured by the caller.
if [[ "${1-}" == "rs-infra-ci" && "${4-}" == "matrix" && "${5-}" == "run" \
    && -n "${CARGO_TARGET_DIR:-}" && -z "${CARGO_RUN_POOL_DIR:-}" ]]; then
    export CARGO_RUN_POOL_DIR="$CARGO_TARGET_DIR/infra-cargo-run"
fi

exec "$project_root/.infra/bootstrap.sh" .infra/bin/infra-tool.sh "$@"
