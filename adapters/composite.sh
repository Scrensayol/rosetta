#!/bin/sh
# Composite (https://composite.mspaint.cc) as a Rosetta decompiler: POST the bytecode, base64,
# with telemetry off so the server doesn't keep test programs. Prints the source; an error the
# server reports is a refusal (exit 3).
# Since 0.6 (2026-12-14) the API runs only the Rust engine (backend=luau answers 400), and it
# limits anonymous callers to 300 requests a minute, 25,000 a UTC day and 5 at once; an account's
# API key doubles those. So requests are spaced out through a lock file ($COMPOSITE_LEDGER/gap-ms,
# 210 ms by default), a short 429 and a 503 "server busy" are waited out, and every answered
# request is counted per UTC day in $COMPOSITE_LEDGER/<date>, for a caller that budgets whole runs
# against the daily cap. A 429 asking for a longer wait than Rosetta's 30 s allows (the daily cap)
# touches $COMPOSITE_LEDGER/quota-hit and is a refusal: the run it happened in has to be redone.
# COMPOSITE_KEY, or the file ~/.config/rosetta/composite-key, is sent as a Bearer key.
set -eu
ledger=${COMPOSITE_LEDGER:-${TMPDIR:-/tmp}/rosetta-composite}
mkdir -p "$ledger"
gap=$(cat "$ledger/gap-ms" 2>/dev/null || echo 210)
key=${COMPOSITE_KEY:-}
if [ -z "$key" ] && [ -r "$HOME/.config/rosetta/composite-key" ]; then key=$(cat "$HOME/.config/rosetta/composite-key"); fi
req=$(mktemp)
body=$(mktemp)
trap 'rm -f "$req" "$body"' EXIT
base64 -w0 "$1" >"$req"
start=$(date +%s)
while :; do
	# one request at a time leaves the gate, gap ms apart, across every copy of this script
	exec 9>"$ledger/stamp.lock"
	flock 9
	now=$(date +%s%N)
	last=$(cat "$ledger/stamp" 2>/dev/null || echo 0)
	wait=$(( (last + gap * 1000000 - now) / 1000000 ))
	if [ "$wait" -gt 0 ]; then sleep "$(printf '%d.%03d' $((wait / 1000)) $((wait % 1000)))"; fi
	date +%s%N >"$ledger/stamp"
	flock -u 9
	code=$(curl -sS -m 25 -o "$body" -w '%{http_code}' -H 'Content-Type: text/plain' \
		${key:+-H "Authorization: Bearer $key"} \
		--data-binary @"$req" 'https://composite.mspaint.cc/decompile?encoding=base64&telemetry=false') || {
		echo "unsupported: request failed" >&2
		exit 3
	}
	if [ "$code" != 429 ]; then
		flock 9
		day="$ledger/$(date -u +%F)"
		echo $(( $(cat "$day" 2>/dev/null || echo 0) + 1 )) >"$day"
		flock -u 9
	fi
	spent=$(( $(date +%s) - start ))
	case $code in
	429)
		after=$(jq -r '(.retryAfter // 60) | ceil' "$body" 2>/dev/null || echo 60)
		if [ $((spent + after)) -gt 25 ]; then
			touch "$ledger/quota-hit"
			break
		fi
		sleep "$after"
		;;
	503) if [ "$spent" -gt 22 ]; then break; fi; sleep 0.5 ;;
	*) break ;;
	esac
done
if [ "$(jq -r '.ok' "$body" 2>/dev/null)" = true ]; then
	jq -r '.source' "$body"
else
	echo "unsupported: HTTP $code: $(jq -r '.error // empty' "$body" 2>/dev/null | head -c 200 | tr '\n' ' ')" >&2
	exit 3
fi
