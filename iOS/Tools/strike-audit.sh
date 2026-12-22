#!/bin/bash
set -eu
cd "$(dirname "$0")/../.."
flags=(-O -j 2)
if [[ "${STRIKE_TRAINING:-0}" == 1 ]]; then flags+=(-DSTRIKE_TRAINING); fi
if [[ $(uname -s) == Linux ]]; then source iOS/Tools/portable/strike-flags.sh; fi
source iOS/Tools/portable/strike-sources.sh
swiftc "${flags[@]}" "${strike_sources[@]}" -o "${1:?Supply an output path for the audit executable}"
