#!/bin/bash
# NumTacStudio smoke test: runs inside the chapter with a minimal environment.
set -euo pipefail

echo "NumTacStudio smoke test"
echo "chapter: ${NUMTAC_CHAPTER:-unknown}"
echo "write roots: ${NUMTAC_WRITE_ROOTS:-unset}"
echo "files:"
ls data plots
