#!/bin/sh
# unreadable.gg (https://unreadable.gg) as a Rosetta decompiler: POST the bytecode, base64 in JSON.
# UNREADABLE_KEY is a member's API key. Without one the API allows 100 decompiles a day, two at a time,
# which is enough to try the adapter but not for a tier.
# The `balanced` preset, the API's default, with one switch off: mathConstants, which prints a number
# as the math expression it stands for (`math.pi / 2`). UNREADABLE_OPTIONS replaces the options.
# Prints the source without its first line, "-- unreadable.gg ~ 12ms": the time differs from run to
# run. A place the decompiler marks as uncertain is a comment in the source, so it is judged like any
# other output. An HTTP error is a refusal (exit 3), except a rate limit or a busy server (429, 503),
# which is waited out and asked again: it says nothing about the program.
set -eu
req=$(mktemp)
body=$(mktemp)
head=$(mktemp)
trap 'rm -f "$req" "$body" "$head"' EXIT
options=${UNREADABLE_OPTIONS:-'{"preset":"balanced","mathConstants":false}'}
base64 -w0 "$1" | jq -Rc --argjson options "$options" '{bytecode: ., options: $options}' >"$req"
for delay in 1 2 4 8 0; do
	code=$(curl -sS -m 25 -o "$body" -D "$head" -w '%{http_code}' -H 'Content-Type: application/json' \
		${UNREADABLE_KEY:+-H "Authorization: Bearer $UNREADABLE_KEY"} \
		--data-binary @"$req" https://api.unreadable.gg/v1/decompile) || {
		echo "unsupported: request failed" >&2
		exit 3
	}
	case $code in 429 | 503) [ "$delay" -gt 0 ] || break ;; *) break ;; esac
	after=$(sed -n 's/^[Rr]etry-[Aa]fter: *\([0-9]*\).*/\1/p' "$head" | head -n 1)
	sleep "${after:-$delay}"
done
if [ "$code" != 200 ]; then
	echo "unsupported: HTTP $code: $(head -c 200 "$body" | tr '\n' ' ')" >&2
	exit 3
fi
jq -r .source "$body" | sed '1,2{/^-- unreadable\.gg ~ [0-9.]*m\{0,1\}s$/d}'
