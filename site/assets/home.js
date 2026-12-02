// the landing page
"use strict";

nav("luau decompiler benchmark");
constellation(document.getElementById("sky"));

document.getElementById("copy").addEventListener("click", async e => {
	const text = document.querySelector(".code pre").textContent.split("\n").filter(l => !l.startsWith("#")).join("\n").trim();
	await navigator.clipboard.writeText(text);
	const label = e.currentTarget.querySelector("span");
	label.textContent = "copied";
	setTimeout(() => (label.textContent = "copy"), 1400);
});

const FEATURES = [
	["flask", "round-trip grading", "the reference is the original bytecode's behavior, never the source text. the output has to recompile at the same profile and print the same thing."],
	["shield", "no self-grading", "every decompiler gets the same bytes and the same judge. rosetta doesn't know or care whose output it's running."],
	["shuffle", "programs nobody tuned for", "hand-written edge cases, programs generated from a seed, and mutants kept only when their bytecode shows something new."],
	["layers", "every optimization level", "each program runs at <span class=keep>-O0</span>, <span class=keep>-O1</span> and <span class=keep>-O2</span>, with debug level 1 and 2. inlining and constant folding are where decompilers break."],
	["ban", "refusing isn't lying", "a clean error exit is a refusal, counted apart from wrong output. a decompiler that knows its limits shouldn't score like one that guesses."],
	["eye", "readability, measured", "passing output is scored against the source: token similarity, size, locals, nesting, added endless loops and recovered names. no llm judge."],
];
document.getElementById("features").innerHTML = FEATURES.map(([ic, title, text], i) =>
	`<div class="feature rise${i === 5 ? "" : ""}" style="--i:${i}"><h3>${icon(ic)}${title}</h3><p>${text}</p></div>`).join("");

// ---- leaderboard ----
// the newest suite only; older suites are on the archive page
// ?tier=hard-quick opens the board on that tier
// (plain "hard" from before the hard tier had two sizes opens hard-quick)
const tierParam = new URLSearchParams(location.search).get("tier");
const boardState = { suite: null, tier: ({ hard: "hard-quick" })[tierParam] || tierParam || "quick" };
async function board() {
	const index = await officialResults();
	const { suiteOf, suites } = suitesOf(index);
	const older = suites.length - 1;
	const { rows, info } = renderBoard(document.getElementById("board"), index, boardState, {
		suites: suites.slice(0, 1), suiteOf, onChange: board,
		foot: st => (older > 0 ? ` <a href="archive?tier=${encodeURIComponent(st.tier)}">${older} older suite${older === 1 ? "" : "s"} in the archive</a>.` : ""),
	});
	document.querySelectorAll(".suite-name").forEach(s => (s.textContent = suites[0] || s.textContent));
	heatmap(rows, info);
	history(index, suiteOf, boardState.tier);
}
board();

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
	const tests = [...new Set(cols.flatMap(r => Object.keys(heatData[r.file])))];
	const passes = t => cols.reduce((n, r) => n + [...(heatData[r.file][t] || "")].filter(c => c === "p").length, 0);
	const usable = t => cols.reduce((n, r) => n + [...(heatData[r.file][t] || "")].filter(c => c !== "u").length, 0);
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
function history(index, suiteOf, tier) {
	const el = document.getElementById("hist");
	// "hard" was hard-quick's name before the hard tier had two sizes
	const tierOf = r => (r.tier === "hard" ? "hard-quick" : r.tier);
	const results = index.results.filter(r => tierOf(r) === tier);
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
		<div class="board-head"><h3>${esc(tier)} tier <small>${suites.length} suites</small></h3></div>
		<div class="heat-scroll"><table class="hist">
			<thead><tr><th>decompiler</th>${suites.map(s => `<th class="num keep">${esc(s)}</th>`).join("")}</tr></thead>
			<tbody>${names.map(name => `<tr><td class="who">${esc(name)}</td>${suites.map(s => {
				const r = at(name, s);
				if (!r) return '<td class="num dim">-</td>';
				const v = pct(r.score);
				return `<td class="num" title="${esc(name)} ${esc(r.version || "")} on ${esc(s)}: ${r.score.passed.toLocaleString()} / ${r.score.total.toLocaleString()}, ${failures(r.totals).toLocaleString()} wrong"><div class="hbar"><i style="width:${v}%"></i></div>${fmtPct(v)}</td>`;
			}).join("")}</tr>`).join("")}</tbody>
		</table></div>
		<div class="board-foot">each suite added programs and grading the last one didn't have (see the readme), so read across a row as "how much of the bar it clears", not as one test run again.</div>`;
}

// ---- the three kinds of result ----
const STATES = [
	["spoofed", "warn", "var(--state-error)", "spoofed result", "the file's own numbers don't add up, or it claims the suite but ran other programs. the viewer says so up top.", 0.9, "81", "90", "9 wrong"],
	["unverified", "bang", "var(--state-warn)", "unverified result", "it adds up, but rosetta didn't publish it. fine for testing your own decompiler; just not proof.", 0.92, "83", "90", "7 wrong"],
	["verified", "check", "var(--accent)", "verified result", "byte for byte an official run from the rosetta repo, listed in its index with a sha-256.", 0.87, "79", "90", "11 wrong"],
];
document.getElementById("states").innerHTML = STATES.map(([cls, ic, color, title, text, f, a, b, sub], i) => `
	<div class="state ${cls} rise" style="--i:${i * 2}">
		<h3>${icon(ic, `style="fill:${color}"`)}${title}</h3>
		<p>${text}</p>
		<div class="mini">${ring(f, Math.round(f * 100) + "%")}<div><div class="mini-score">${a}<span> / ${b}</span></div><small>${sub}</small></div></div>
	</div>`).join("");
new IntersectionObserver((entries, obs) => {
	for (const e of entries) if (e.isIntersecting) { animateIn(e.target); obs.unobserve(e.target); }
}, { threshold: 0.3 }).observe(document.getElementById("states"));
