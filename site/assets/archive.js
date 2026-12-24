// the archive: leaderboards of every suite but the newest
"use strict";

nav("archive");

// ?suite=rosetta-3&tier=full opens that board; plain "hard" (rosetta-1's name for hard-quick) still
// works, and one of rosetta-8's tiers opens the older one closest to it
const params = new URLSearchParams(location.search);
const state = { suite: params.get("suite"), tier: { hard: "hard-quick", ...TIER_BEFORE }[params.get("tier")] || params.get("tier") || "quick" };
async function draw() {
	const index = await officialResults();
	const { suiteOf, suites } = suitesOf(index);
	const older = suites.slice(1);
	const el = document.getElementById("board");
	if (!older.length) {
		el.innerHTML = '<div class="empty">nothing archived yet: every result is on the current suite.</div>';
		return;
	}
	renderBoard(el, index, state, {
		suites: older, suiteOf, archived: true,
		onChange: () => { history.replaceState(null, "", `?suite=${encodeURIComponent(state.suite)}&tier=${encodeURIComponent(state.tier)}`); draw(); },
	});
	document.querySelectorAll(".suite-name").forEach(s => (s.textContent = suites[0]));
}
draw();
