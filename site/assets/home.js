// the landing page
"use strict";

// the boards moved to their own page: old links to them still land there
if (["#leaderboard", "#heatmap", "#history"].includes(location.hash)) location.replace(`leaderboard${location.search}${location.hash === "#leaderboard" ? "" : location.hash}`);

nav("luau decompiler benchmark");
constellation(document.getElementById("sky"));

document.getElementById("copy").addEventListener("click", async e => {
	const text = document.querySelector(".code pre").textContent.split("\n").filter(l => !l.startsWith("#")).join("\n").trim();
	await navigator.clipboard.writeText(text);
	const label = e.currentTarget.querySelector("span");
	label.textContent = "copied";
	setTimeout(() => (label.textContent = "copy"), 1400);
});

const pre = document.querySelector(".code pre");
const edge = () => pre.classList.toggle("more", pre.scrollWidth - pre.clientWidth - pre.scrollLeft > 2);
pre.addEventListener("scroll", edge, { passive: true });
addEventListener("resize", edge);
edge();

const FEATURES = [
	["flask", "round-trip grading", "the reference is the original bytecode's behavior, never the source text. the output has to recompile at the same profile and print the same thing."],
	["shield", "no self-grading", "every decompiler gets the same bytes and the same judge. rosetta doesn't know or care whose output it's running."],
	["shuffle", "programs nobody tuned for", "hand-written edge cases, programs generated from a seed, and mutants kept only when their bytecode shows something new."],
	["layers", "every optimization level", "each program runs at <span class=keep>-O0</span>, <span class=keep>-O1</span> and <span class=keep>-O2</span>, with debug level 1 and 2. inlining and constant folding are where decompilers break."],
	["ban", "refusing isn't lying", "a clean error exit is a refusal and only costs the pass. wrong output that looks right costs half a pass more, so guessing has to be right more than a third of the time to pay off."],
	["eye", "readability, measured", "one tier only passes output that reads like the original: its size, nesting, loops, method calls and local names, and the types of its functions. no llm judge."],
];
document.getElementById("features").innerHTML = FEATURES.map(([ic, title, text], i) =>
	`<div class="feature rise${i === 5 ? "" : ""}" style="--i:${i}"><h3>${icon(ic)}${title}</h3><p>${text}</p></div>`).join("");

// ---- the top of the board ----
// the current suite's main tier, top three, who leads the others, and the way to the rest
async function podium() {
	const index = await officialResults();
	const { suiteOf, suites } = suitesOf(index);
	const live = index.results.filter(r => !r.archived && suiteOf(r) === suites[0]);
	const main = mainTier(live.map(r => r.tier));
	const top = t => live.filter(r => r.tier === t).sort(byPlace);
	const rows = top(main);
	const el = document.getElementById("podium");
	if (!rows.length) {
		el.innerHTML = '<div class="empty">no official results on the current suite yet.</div>';
		return;
	}
	el.innerHTML = rows.slice(0, 3).map((r, i) => `
		<a class="pod rise" style="--i:${i * 2}" href="result?r=${encodeURIComponent(r.file.replace(/\.json$/, ""))}">
			<span class="pod-rank">#${i + 1}</span>
			<span class="pod-name keep">${esc(r.decompiler)}<small>${esc(r.version || "")}</small></span>
			<span class="pod-pct">${fmtPct(placed(r))}</span>
			<span class="pod-sub">${r.score.passed.toLocaleString()} / ${r.score.total.toLocaleString()} · ${wrongs(r).toLocaleString()} wrong</span>
		</a>`).join("");
	const others = ["hostile", "recovery"].map(t => [t, top(t)[0]]).filter(([, r]) => r);
	document.getElementById("podium-note").innerHTML = `${esc(main)} tier of ${esc(suites[0])}, ${rows.length} decompiler${rows.length === 1 ? "" : "s"} on it.${others.length ? ` ${others.map(([t, r]) => `first on <a href="leaderboard?tier=${t}#board-band">${t}</a>: <span class="keep">${esc(r.decompiler)}</span>, ${fmtPct(placed(r))}`).join(". ")}.` : ""}`;
}
podium();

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
