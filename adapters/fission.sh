#!/bin/sh
# Fission (https://github.com/SecondNewtonLaw/Fission) as a Rosetta decompiler, through its own
# HTTP server. Start that first: Fission.Server --port 8790 --max-concurrency 8 --max-queued 64
# (FISSION_URL overrides http://127.0.0.1:8790). Default flags, vanilla mode. Prints the source;
# an error the server reports is a refusal (exit 3), and a busy server (503) is asked again.
# A dropped connection means the server died mid-request (run.sh restarts it): the adapter waits
# for it and asks again, so programs that were only in flight beside the one that killed it aren't
# blamed. A program the server dies on three times is Fission's crash (exit 101, which Rosetta reads
# as a crash, like a Rust panic); with FISSION_CRASHES set, its bytecode is kept there.
set -u
url=${FISSION_URL:-http://127.0.0.1:8790}
req=$(mktemp)
body=$(mktemp)
trap 'rm -f "$req" "$body"' EXIT
base64 -w0 "$1" | jq -Rc '{mode: "vanilla", bytecode: ., timeout: 25}' >"$req"
drops=0
tries=0
while [ $tries -lt 60 ]; do
	tries=$((tries + 1))
	code=$(curl -sS -m 28 -o "$body" -w '%{http_code}' -H 'Content-Type: application/json' \
		--data-binary @"$req" "$url/decompile" 2>/dev/null)
	rc=$?
	case $rc in
	0) [ "$code" = 503 ] || break; sleep 0.2 ;;
	7) sleep 0.5 ;; # nothing listening: the server is restarting
	52 | 56)         # it died with this request open
		drops=$((drops + 1))
		if [ $drops -ge 3 ]; then
			if [ -n "${FISSION_CRASHES:-}" ]; then
				mkdir -p "$FISSION_CRASHES"
				cp "$1" "$FISSION_CRASHES/$(sha256sum "$1" | cut -c1-16).luauc"
			fi
			echo "crash: Fission.Server died on this program $drops times" >&2
			exit 101
		fi
		sleep 1 ;;
	*) echo "unsupported: request failed (curl $rc)" >&2; exit 3 ;;
	esac
done
[ $rc = 0 ] || { echo "crash: Fission.Server never came back (curl $rc)" >&2; exit 101; }
if [ "$(jq -r '.ok' "$body" 2>/dev/null)" = true ]; then
	jq -r '.result.decompilationOutput' "$body"
else
	echo "unsupported: HTTP $code: $(jq -r '.error // .result.resultCode // empty' "$body" 2>/dev/null | head -c 200 | tr '\n' ' ')" >&2
	exit 3
fi
