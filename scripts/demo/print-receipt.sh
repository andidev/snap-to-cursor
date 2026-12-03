#!/bin/sh
# Print the demo receipt (see print-receipt.py). For the agent clip, the
# session is started with DEMO_WRONG_TOTAL=1 so the printout has a mistake
# to find without the command giving it away.
#   ESCPOS_PYTHON  python with python-escpos installed (default: python3)
PY="${ESCPOS_PYTHON:-python3}"
DYLD_LIBRARY_PATH="/opt/homebrew/lib${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}" \
  exec "$PY" "$(dirname "$0")/print-receipt.py" ${DEMO_WRONG_TOTAL:+--wrong-total} "$@"
