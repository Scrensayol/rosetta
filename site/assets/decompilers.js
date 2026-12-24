// the decompilers page: a card for every decompiler rosetta grades (decompilers.json and every
// name on the board), with how it runs and how it does on the current suite
"use strict";

nav("decompilers");

const safeLogo = p => /^assets\/logos\/[\w.-]+\.(svg|png)$/.test(p || "") ? p : null;
const ACCESS = { web: "web", "local binary": "local", "self-hosted": "self-hosted" };
// the tiers a card shows a bar for, when they've run
const CARD_TIERS = ["correct", "hostile", "recovery", "quick", "full", "spoof", "hard-full", "obfuscated", "nightmare", "readable"];
const FILTERS = [
	["all", () => true],
	["web", c => c.info?.access === "web"],
	["local", c => ["local binary", "self-hosted"].includes(c.info?.access)],
	["open source", c => c.info?.open_source === true],
	["free", c => c.info?.pricing?.model === "free"],
];
let filter = new URLSearchParams(location.search).get("show") || "all";

const names = by => [by || []].flat().map(p => (typeof p === "string" ? p : p.name)).filter(Boolean);
const aiLabel = ai => { const l = !ai ? null : typeof ai === "string" ? ai : ai.label || "ai assisted"; return l && !/\bai\b/.test(l) ? `ai ${l}` : l; };

function card(c, i, suite) {
	const { name, info, live, last } = c;
	const logo = safeLogo(info?.icon);
	const by = names(info?.by);
	// one that has two rows on a tier (composite did, by backend): the best of them speaks for the card
	const best = t => live.filter(r => r.tier === t).sort(byPlace)[0];
	const tiers = new Set(live.map(r => r.tier));
	const lead = best(mainTier([...tiers]));
	const shown = CARD_TIERS.filter(t => tiers.has(t)).slice(0, 4);
	const tags = [
		info?.access && [ACCESS[info.access] || info.access, ""],
		info?.open_source === true ? ["open source", "ok"] : info?.open_source === false ? ["closed source", ""] : null,
		info?.pricing?.model && [info.pricing.model, info.pricing.model === "free" ? "ok" : ""],
		aiLabel(info?.ai) && [aiLabel(info.ai), "dim"],
	].filter(Boolean);
	const score = lead
		? `<span class="dcc-score"><b>${fmtPct(placed(lead))}</b><small>${esc(lead.tier)}${twice(live, lead.tier) ? `, ${esc(lead.version)}` : ""}</small></span>`
		: last ? `<span class="dcc-score old"><b>${fmtPct(placed(last))}</b><small>${esc(last.tier)} on ${esc(last.suite)}</small></span>` : "";
	return `<a class="dcc rise" style="--i:${i}" href="decompiler?name=${encodeURIComponent(name)}">
		<div class="dcc-head">
			${logo ? `<img class="dcc-logo" src="${esc(logo)}" alt="" loading="lazy">` : `<span class="dcc-mono">${esc(name[0])}</span>`}
			<div class="dcc-title"><h3 class="keep">${esc(name)}</h3>${by.length ? `<small class="keep">by ${esc(by.join(" & "))}</small>` : ""}</div>
			${score}
		</div>
		${info?.about ? `<p class="dcc-about">${esc(info.about)}</p>` : `<p class="dcc-about dim">nothing listed about it yet.</p>`}
		${tags.length ? `<div class="dcc-tags">${tags.map(([t, cls]) => `<span class="${cls}">${esc(t)}</span>`).join("")}</div>` : ""}
		${shown.length ? `<div class="dcc-bars">${shown.map(t => {
			const r = best(t), v = placed(r), wrong = wrongs(r);
			return `<div class="dcc-bar"><span>${esc(t)}</span><i><b style="width:${v}%"></b></i><span class="v">${fmtPct(v)}</span><span class="w${wrong ? " bad" : ""}">${wrong ? `${wrong.toLocaleString()} wrong` : ""}</span></div>`;
		}).join("")}</div>` : `<div class="dcc-bars none">not on ${esc(suite)} yet${last ? `: its newest run is ${esc(last.suite)}'s` : ""}.</div>`}
		<div class="dcc-foot"><span>${live.length ? `${tiers.size} tier${tiers.size === 1 ? "" : "s"} on ${esc(suite)}` : "no current run"}</span>${icon("arrow")}</div>
	</a>`;
}
const twice = (rs, t) => rs.filter(r => r.tier === t).length > 1;

async function start() {
	const [profiles, index] = await Promise.all([fetchJSON("decompilers.json").catch(() => ({})), officialResults()]);
	const { suiteOf, suites } = suitesOf(index);
	const suite = suites[0] || "rosetta";
	// an archived result's suite is its folder
	const suiteName = r => (r.archived ? r.file.split("/")[0] : suiteOf(r));
	const all = [...new Set([...index.results.map(r => r.decompiler), ...Object.keys(profiles).filter(k => k !== "_about")])];
	const cards = all.map(name => {
		const runs = index.results.filter(r => r.decompiler === name);
		const live = runs.filter(r => !r.archived && suiteName(r) === suite);
		const newest = runs.filter(r => !live.includes(r)).sort((a, b) => suiteNumber(suiteName(b)) - suiteNumber(suiteName(a)) || MAIN_TIERS.includes(b.tier) - MAIN_TIERS.includes(a.tier))[0];
		return { name, info: Object.hasOwn(profiles, name) ? profiles[name] : null, live, last: newest && { ...newest, suite: suiteName(newest) } };
	});
	const leadOf = c => Math.max(-1, ...c.live.filter(r => MAIN_TIERS.includes(r.tier)).map(placed));
	cards.sort((a, b) => (b.live.length > 0) - (a.live.length > 0) || leadOf(b) - leadOf(a) || a.name.localeCompare(b.name));

	const draw = () => {
		const keep = (FILTERS.find(([f]) => f === filter) || FILTERS[0])[1];
		const shown = cards.filter(keep);
		document.getElementById("filter").innerHTML = `<div class="chips">${FILTERS.map(([f]) => `<button class="chip ${f === filter ? "on" : ""}" data-f="${f}">${f}<small>${cards.filter((FILTERS.find(([g]) => g === f))[1]).length}</small></button>`).join("")}</div>`;
		document.getElementById("cards").innerHTML = shown.map((c, i) => card(c, i, suite)).join("") || '<div class="empty">nothing matches.</div>';
		document.querySelectorAll("[data-f]").forEach(b => b.addEventListener("click", () => {
			filter = b.dataset.f;
			history.replaceState(null, "", filter === "all" ? location.pathname : `?show=${encodeURIComponent(filter)}`);
			draw();
		}));
	};
	draw();
}
start();
