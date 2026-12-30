# Development caches live next to the repo so a full system drive does not matter.
R="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -W 2>/dev/null || pwd)"
export CARGO_HOME="$R/.cache/cargo" TMP="$R/.cache/tmp" TEMP="$R/.cache/tmp" npm_config_cache="$R/.cache/npm"
export UV_CACHE_DIR="$R/.cache/uv" UV_PYTHON_INSTALL_DIR="$R/.cache/uvpython"
export VODCRAFTER_DATA="${VODCRAFTER_DATA:-$R/.vodcrafter-dev}"
export VODCRAFTER_PYTHON_DIR="$R/python"
