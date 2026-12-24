// the leaderboard page: every tier at once, one tier's board, where they break and over the suites
"use strict";

nav("leaderboard");

// ?tier=hostile opens the board on that tier, and a link to a tier from before rosetta-8 on the one
// that asks what it did
const params = new URLSearchParams(location.search);
const boardState = { suite: null, tier: TIER_SINCE[params.get("tier")] || params.get("tier") || "correct" };

async function board() {
	const index = await officialResults();
	const { suiteOf, suites } = suitesOf(index);
	const older = suites.length - 1;
	const { rows, info } = renderBoard(document.getElementById("board"), index, boardState, {
		suites: suites.slice(0, 1), suiteOf,
		onChange: () => { history.replaceState(null, "", `?tier=${encodeURIComponent(boardState.tier)}#board-band`); board(); },
		foot: st => (older > 0 ? ` <a href="archive?tier=${encodeURIComponent(st.tier)}">${older} older suite${older === 1 ? "" : "s"} in the archive</a>.` : ""),
	});
	overview(index, suiteOf, suites[0]);
	heatmap(rows, info);
	suiteHistory(index, suiteOf, boardState.tier);
}
board();
siteNotes().then(d => { document.getElementById("notes").innerHTML = notesBanner(d, d.notes || []); });

// ---- every tier at once ----
// the current suite's results as decompilers by tiers: a cell is that tier's score, tinted by it,
// and opens the result; the tier the board below shows is marked
function overview(index, suiteOf, suite) {
	const el = document.getElementById("overview");
	const results = index.results.filter(r => !r.archived && suiteOf(r) === suite);
	if (!results.length) {
		el.innerHTML = '<div class="empty">no official results on this suite yet.</div>';
		return;
	}
	const tiers = [...new Set(results.map(r => r.tier))].sort((a, b) => (TIER_ORDER.includes(a) ? TIER_ORDER.indexOf(a) : 99) - (TIER_ORDER.includes(b) ? TIER_ORDER.indexOf(b) : 99));
	// a decompiler that ran twice on one tier (composite's two backends) is a row per version
	const twice = new Set(results.filter(r => results.some(o => o !== r && o.decompiler === r.decompiler && o.tier === r.tier)).map(r => r.decompiler));
	const key = r => (twice.has(r.decompiler) ? `${r.decompiler} ${r.version || ""}`.trim() : r.decompiler);
	const names = [...new Set(results.map(key))];
	const at = (n, t) => results.find(r => key(r) === n && r.tier === t);
	// the most tiers run first, then the best average over them. malformed stays out of it: nearly
	// everyone passes all of it, so it would only pull the averages together
	const quiet = t => t === "malformed" && results.some(r => r.ranking);
	const mean = n => { const rs = tiers.filter(t => !quiet(t)).map(t => at(n, t)).filter(Boolean); return rs.reduce((a, r) => a + placed(r), 0) / (rs.length || 1); };
	const ran = n => tiers.filter(t => at(n, t)).length;
	names.sort((a, b) => ran(b) - ran(a) || mean(b) - mean(a) || a.localeCompare(b));
	const groups = [];
	for (const t of tiers) {
		const g = tierGroup(t);
		if (groups.at(-1)?.[0] === g) groups.at(-1)[1]++;
		else groups.push([g, 1]);
	}
	const cell = (n, t) => {
		const r = at(n, t);
		if (!r) return `<td class="ov dim${t === boardState.tier ? " cur" : ""}">-</td>`;
		const v = placed(r), wrong = wrongs(r), broke = failed(r);
		// the tint grows with the square of the score, so 60% and 95% don't look alike
		const a = quiet(t) ? 0.03 : (0.05 + 0.4 * (v / 100) ** 2).toFixed(3);
		return `<td class="ov${quiet(t) ? " quiet" : ""}${t === boardState.tier ? " cur" : ""}" style="--a:${a}"><a href="result?r=${encodeURIComponent(r.file.replace(/\.json$/, ""))}" title="${esc(n)} ${esc(r.version || "")} · ${esc(t)}: ${r.score.passed.toLocaleString()} / ${r.score.total.toLocaleString()}${r.ranking && !quiet(t) ? ` (${fmtPct(pct(r.score))} public score)` : ""}, ${wrong.toLocaleString()} wrong, ${broke ? `${broke.toLocaleString()} failed, ` : ""}${(r.totals.refused || 0).toLocaleString()} refused">${fmtPct(v)}${wrong ? `<small>${wrong.toLocaleString()} wrong</small>` : ""}</a></td>`;
	};
	el.innerHTML = `
		<div class="board-head"><h3>suite <span class="keep">${esc(suite)}</span> <small>${names.length} decompiler${names.length === 1 ? "" : "s"} · ${tiers.length} tier${tiers.length === 1 ? "" : "s"}</small></h3></div>
		<div class="heat-scroll"><table class="overview">
			<thead>
				<tr class="ov-groups"><th></th>${groups.map(([g, n]) => `<th colspan="${n}">${g}</th>`).join("")}</tr>
				<tr><th class="who">decompiler</th>${tiers.map(t => `<th class="ov-t${t === boardState.tier ? " cur" : ""}"><button data-ov-tier="${esc(t)}">${esc(t)}</button></th>`).join("")}</tr>
			</thead>
			<tbody>${names.map(n => `<tr><td class="who"><a href="decompiler?name=${encodeURIComponent(n.split(" ")[0])}">${esc(n)}</a></td>${tiers.map(t => cell(n, t)).join("")}</tr>`).join("")}</tbody>
		</table></div>
		<div class="board-foot">click a tier to open its board below, or a cell for that result. the brighter the cell, the higher the score; a dash is a tier that decompiler hasn't run on this suite yet.${results.some(r => r.ranking) ? " percentages are rankings: passes, less half of one for every wrong output. rows go by their average over correct, hostile and recovery; malformed only checks for crashes, so it isn't in that." : ""}</div>`;
	el.querySelectorAll("[data-ov-tier]").forEach(b => b.addEventListener("click", () => {
		boardState.tier = b.dataset.ovTier;
		history.replaceState(null, "", `?tier=${encodeURIComponent(boardState.tier)}#board-band`);
		board();
		document.getElementById("board-band").scrollIntoView({ behavior: reduced ? "auto" : "smooth" });
	}));
}

// ---- where they break ----
// results/heat.json (written by build-index.sh) holds every result's letters for each case and
// library; it's only fetched once the heatmap comes into view
let heatData = null;
let heatWanted = null;
let heatAll = false;
function heatmap(rows, info) {
	heatWanted = { rows, info };
	if (heatData) drawHeat();
}
new IntersectionObserver(async (entries, obs) => {
	if (!entries.some(e => e.isIntersecting)) return;
	obs.disconnect();
	heatData = await fetchJSON("results/heat.json").catch(() => ({}));
	drawHeat();
}, { rootMargin: "300px" }).observe(document.getElementById("heatmap"));

function drawHeat() {
	const el = document.getElementById("heat");
	const { rows, info } = heatWanted || { rows: [] };
	const cols = rows.filter(r => heatData[r.file]);
	if (!cols.length) {
		el.innerHTML = '<div class="empty">no per-test results for this tier yet.</div>';
		return;
	}
	const profiles = info?.profiles || 6;
	const passes = t => cols.reduce((n, r) => n + [...(heatData[r.file][t] || "")].filter(c => c === "p").length, 0);
	const usable = t => cols.reduce((n, r) => n + [...(heatData[r.file][t] || "")].filter(c => !UNCOUNTED.has(c)).length, 0);
	// a test this tier has nothing to ask of isn't one (no types in it, say)
	const tests = [...new Set(cols.flatMap(r => Object.keys(heatData[r.file])))].filter(t => usable(t));
	// hardest first: the fewest passes of the round trips anyone could pass
	const ranked = tests.map(t => ({ t, p: passes(t), u: usable(t) })).sort((a, b) => a.p / (a.u || 1) - b.p / (b.u || 1) || a.t.localeCompare(b.t));
	const clean = ranked.filter(x => x.p === x.u);
	const shown = heatAll ? ranked : ranked.filter(x => x.p !== x.u);
	const cell = (r, t) => {
		const letters = heatData[r.file][t];
		if (!letters) return `<td class="hc"><span class="dim">-</span></td>`;
		const why = [...letters].map(c => VERDICT[c] || c);
		return `<td class="hc" title="${esc(r.decompiler)} · ${esc(t)}\n${why.join(", ")}"><div class="dots">${[...letters].map(c => `<i class="dot ${c}"></i>`).join("")}</div></td>`;
	};
	el.innerHTML = `
		<div class="board-head"><h3>${shown.length} of ${tests.length} tests <small>${clean.length} passed everywhere by everyone${heatAll ? "" : ", hidden"}</small></h3>
			<div class="chips"><button class="chip ${heatAll ? "" : "on"}" data-heat="hard">hardest</button><button class="chip ${heatAll ? "on" : ""}" data-heat="all">all</button></div></div>
		<div class="heat-scroll"><table>
			<thead><tr><th class="ht">test</th>${cols.map(r => `<th class="hc"><span>${esc(r.decompiler)}</span><small class="keep">${esc(r.version || "")}</small></th>`).join("")}</tr></thead>
			<tbody>${shown.map(({ t, p, u }) => `<tr><td class="ht"><span class="keep">${esc(t.replace(/^cases\//, ""))}</span><small>${p} / ${u}</small></td>${cols.map(r => cell(r, t)).join("")}</tr>`).join("")}</tbody>
		</table></div>
		<div class="board-foot">${profiles} bars per cell, one per profile in the result's order. the number beside a test is round trips passed by every decompiler together.</div>`;
	el.querySelectorAll("[data-heat]").forEach(b => b.addEventListener("click", () => { heatAll = b.dataset.heat === "all"; drawHeat(); }));
}

// ---- over the suites ----
function suiteHistory(index, suiteOf, tier) {
	const el = document.getElementById("hist");
	// before rosetta-8, the older tier closest to this one ("hard" was hard-quick's name before the
	// hard tier had two sizes)
	const before = TIER_BEFORE[tier];
	const tierOf = r => (r.tier === "hard" ? "hard-quick" : r.tier);
	const results = index.results.filter(r => [tier, before].includes(tierOf(r)));
	const suites = [...new Set(results.map(suiteOf))].sort((a, b) => suiteNumber(a) - suiteNumber(b) || a.localeCompare(b));
	if (suites.length < 2) {
		el.innerHTML = `<div class="empty">the ${esc(tier)} tier has only run in ${suites.length ? esc(suites[0]) : "no suite"} so far.</div>`;
		return;
	}
	// a decompiler is a row, and one that ran twice in a suite (composite's two backends) is a row
	// per version; the newest suite's ranking orders them, then whoever left earlier
	const twice = new Set(results.filter((r, i) => results.some((o, j) => j !== i && o.decompiler === r.decompiler && suiteOf(o) === suiteOf(r))).map(r => r.file));
	const key = r => (twice.has(r.file) ? `${r.decompiler} ${r.version || ""}`.trim() : r.decompiler);
	const names = [...new Set(results.map(key))];
	const at = (name, s) => results.find(r => key(r) === name && suiteOf(r) === s);
	const order = name => {
		for (let i = suites.length - 1; i >= 0; i--) {
			const r = at(name, suites[i]);
			if (r) return [suites.length - i, -pct(r.score)];
		}
		return [99, 0];
	};
	names.sort((a, b) => { const [x, y] = [order(a), order(b)]; return x[0] - y[0] || x[1] - y[1] || a.localeCompare(b); });
	el.innerHTML = `
		<div class="board-head"><h3>${esc(tier)} tier <small>${suites.length} suites${before ? `, the ${esc(before)} tier before rosetta-8` : ""}</small></h3></div>
		<div class="heat-scroll"><table class="hist">
			<thead><tr><th>decompiler</th>${suites.map(s => `<th class="num keep">${esc(s)}</th>`).join("")}</tr></thead>
			<tbody>${names.map(name => `<tr><td class="who">${esc(name)}</td>${suites.map(s => {
				const r = at(name, s);
				if (!r) return '<td class="num dim">-</td>';
				const v = pct(r.score);
				return `<td class="num" title="${esc(name)} ${esc(r.version || "")} on ${esc(s)}: ${r.score.passed.toLocaleString()} / ${r.score.total.toLocaleString()}, ${wrongs(r).toLocaleString()} wrong"><div class="hbar"><i style="width:${v}%"></i></div>${fmtPct(v)}</td>`;
			}).join("")}</tr>`).join("")}</tbody>
		</table></div>
		<div class="board-foot">each suite added programs and grading the last one didn't have (see the readme), so read across a row as "how much of the bar it clears", not as one test run again.${before ? " these are scores, passes over the public programs, since older suites had no ranking." : ""}</div>`;
}

