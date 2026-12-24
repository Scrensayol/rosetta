#!/bin/sh
# Rebuilds results/index.json from the official result files next to it: each file's SHA-256 (what
# the site checks a dropped file against) and a summary for the leaderboard, plus, for every suite
# they ran, a hash of each section's program names, so a file that claims the suite but ran other
# programs shows up as spoofed. Results of tiers with levels (hostile, and the older hard, spoof and
# obfuscated ones) also get their score at each.
# Run it after adding or replacing a result. Needs jq and sha256sum. Failure galleries
# (<result>.gallery.json, see `rosetta gallery`) sit beside their results and aren't indexed.
# Results of an older suite live in a directory named after it (results/rosetta-1/): they stay
# verified and the leaderboard can still show them, as archived.
# Results are listed best first: by their ranking from rosetta-8 on, by their score before.
# It also writes results/heat.json: every result's letters for each hand-written case and library,
# which the home page's heatmap reads instead of every whole result file.
set -eu
cd "$(dirname "$0")/results"
# decompilers that only run as a web API: their time is the network's, so the board says so
web='["lua.expert", "composite", "luacid", "luarust", "oracle"]'
entries=$(mktemp)
suites=$(mktemp)
heat=$(mktemp)
trap 'rm -f "$entries" "$suites" "$heat"' EXIT
for f in *.json */*.json; do
	[ -f "$f" ] || continue
	[ "$f" = index.json ] && continue
	[ "$f" = heat.json ] && continue
	# a result's failure gallery rides along with it but isn't a result
	case $f in *.gallery.json) continue ;; esac
	case $f in */*) archived=true ;; *) archived=false ;; esac
	sum=$(sha256sum "$f" | cut -d' ' -f1)
	jq -c --arg file "$f" --arg sum "$sum" --argjson web "$web" --argjson archived "$archived" '{
		file: $file, sha256: $sum, decompiler: .decompiler.name, version: .decompiler.version, options: .decompiler.options,
		tier: .suite.tier, hash: .suite.hash, score, ranking: (.ranking // null), private: (.private // null), totals, same_calls, same_output, created, seconds,
		web: (.decompiler.name as $n | $web | index($n) != null), archived: $archived,
		# (hostile has two kinds of level, x and s, so there the letter stays; recovery only has one)
		levels: ((if .suite.tier == "hostile" then "\\+(?<l>[xs][0-9])" elif .suite.tier == "recovery" then "^$(?<l>)" else "\\+[xobs](?<l>[0-9])" end) as $re
			| [.profiles[] | (capture($re) // {l: null}) | .l] as $lv
			| if ($lv | map(select(. != null)) | length) == 0 then null else
				reduce (.sections[].tests[].results | split("") | to_entries[]) as $e ({};
					$lv[$e.key] as $l
					| if $l == null or $e.value == "u" or $e.value == "n" then . else .[$l].total += 1 | (if $e.value == "p" then .[$l].passed += 1 else . end) end)
				| with_entries(.value.passed //= 0)
			end)
	}' "$f" >>"$entries"
	sections=$(jq -r '.sections[].id' "$f" | while read -r id; do
		names=$(jq -j --arg id "$id" '[.sections[] | select(.id == $id) | .tests[].name] | join("\n")' "$f" | sha256sum | cut -d' ' -f1)
		count=$(jq --arg id "$id" '[.sections[] | select(.id == $id) | .tests[]] | length' "$f")
		printf '{"%s": {"count": %s, "names": "%s"}}\n' "$id" "$count" "$names"
	done | jq -s 'add')
	jq -c --argjson sections "$sections" '{(.suite.hash): {name: .suite.name, tier: .suite.tier, profiles: (.profiles | length), sections: $sections}}' "$f" >>"$suites"
	jq -c --arg file "$f" '{($file): ([.sections[] | select(.id == "cases" or .id == "libraries") | .id as $s | .tests[] | {key: "\($s)/\(.name)", value: .results}] | from_entries)}' "$f" >>"$heat"
done
jq -sc 'add // {}' "$heat" >heat.json
jq -n --slurpfile e "$entries" --slurpfile s "$suites" '
	def place: if .ranking then .ranking.percent else .score.passed / .score.total * 100 end;
	def tier: .tier as $t | ["correct", "quick", "hostile", "recovery"] | index($t) // 9;
	{results: ($e | sort_by(.archived, tier, -place, .decompiler)), suites: ($s | add)}' >index.json
echo "indexed $(jq '.results | length' index.json) results in $(pwd)/index.json"
