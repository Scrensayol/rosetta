// a decompiler's page: who makes it, where to get it (decompilers.json) and every official run it
// has had (results/index.json). ?name=<decompiler.name>, and ?from=<result> marks the run you came from
"use strict";

nav("decompiler");
const main = document.getElementById("main");
const params = new URLSearchParams(location.search);

const safeUrl = u => /^https?:\/\//i.test(u || "") ? u : null;
const ext = (url, label) => safeUrl(url) ? `<a href="${esc(url)}" target="_blank" rel="noopener">${esc(label)} ${icon("open", 'class="dc-ext"')}</a>` : "";
const host = u => { try { return new URL(u).host.replace(/^www\./, ""); } catch { return u; } };
const shortDate = s => s ? new Date(s).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" }) : "";
const resultHref = r => `result?r=${encodeURIComponent(r.file.replace(/\.json$/, ""))}`;
// a suite by name: each tier of one has its own hash; an archived result sits in a folder named after its suite
const suiteOf = (r, index) => r.archived ? r.file.split("/")[0] : index.suites[r.hash]?.name || r.hash;
const TIER_ORDER = ["quick", "full", "hard-quick", "hard-full", "obfuscated", "observed", "line-exact", "nightmare", "malformed"];
const tierRank = t => TIER_ORDER.includes(t) ? TIER_ORDER.indexOf(t) : TIER_ORDER.length;
// a logo is a file in assets/logos/, shown as an image (an svg there can't run anything)
const localLogo = p => /^assets\/logos\/[\w.-]+\.(svg|png)$/.test(p || "") ? p : null;
const logoImg = (p, alt, cls) => localLogo(p) ? `<img class="${cls}" src="${esc(p)}" alt="${esc(alt)}" loading="lazy">` : "";
// which company a model is from, by its name
const MODEL_LOGO = [[/^claude/i, "claude"], [/^(gpt|codex|o\d)/i, "openai"], [/^gemini/i, "gemini"], [/^deepseek/i, "deepseek"]];
const modelLogo = m => { const hit = MODEL_LOGO.find(([re]) => re.test(m)); return hit ? `assets/logos/${hit[1]}.svg` : null; };
const people = by => [by || []].flat().map(p => typeof p === "string" ? esc(p) : safeUrl(p.url) ? `<a href="${esc(p.url)}" target="_blank" rel="noopener">${esc(p.name)}</a>` : esc(p.name)).join(" &amp; ");
const forkChain = f => [f || []].flat().map((x, i) => `${i ? ", a fork of " : ""}${safeUrl(x.url) ? ext(x.url, x.name) : esc(x.name)}`).join("");

// ai use: the label, the logos of whoever's models it disclosed, and the full list on hover or focus
function aiUse(ai) {
	if (!ai) return "";
	if (typeof ai === "string") return esc(ai);
	const agents = ai.agents || [];
	if (!agents.length) return esc(ai.label || "");
	const logos = [...new Set(agents.map(modelLogo).filter(Boolean))];
	return `<span class="dc-ai" tabindex="0">${esc(ai.label || "ai assisted")}<span class="dc-ai-logos">${logos.map(l => logoImg(l, "", "dc-ai-logo")).join("")}</span>
		<span class="dc-pop" role="tooltip"><span class="dc-pop-h">${agents.length} model${agents.length === 1 ? "" : "s"}${ai.from ? ` · ${esc(ai.from)}` : ""}</span>
			${agents.map(a => `<span class="dc-pop-row">${logoImg(modelLogo(a), "", "dc-ai-logo") || `<i class="dc-ai-logo"></i>`}${esc(a)}</span>`).join("")}</span></span>`;
}

// the plans, as cards side by side
function plans(info) {
	if (!info?.plans?.length) return "";
	return `<section class="section rise" style="--i:3">
		<div class="section-head"><h2>plans</h2><span class="grow"></span>${info.pricing?.model ? `<span class="count">${esc(info.pricing.model)}</span>` : ""}</div>
		<div class="dc-plans">${info.plans.map(p => `
			<div class="dc-plan${p.highlight ? " hl" : ""}">
				<div class="dc-plan-name">${esc(p.name)}</div>
				<div class="dc-plan-price"><b class="keep">${esc(p.price)}</b>${p.period ? `<span>${esc(p.period)}</span>` : ""}</div>
				${p.blurb ? `<p class="dc-plan-blurb">${esc(p.blurb)}</p>` : ""}
				<div class="dc-plan-feats">${(p.features || []).map(f => Array.isArray(f) ? `<div><span>${esc(f[0])}</span><b class="keep">${esc(f[1])}</b></div>` : `<div><b>${esc(f)}</b></div>`).join("")}</div>
				${p.providers?.length ? `<div class="dc-providers"><span>key providers</span><div>${p.providers.map(v => `<span class="dc-provider${v.available === false ? " off" : ""}" title="${esc(v.name)}${v.available === false ? ": unavailable" : ""}">${logoImg(v.logo, "", "dc-provider-logo")}${esc(v.name)}${v.available === false ? `<em>unavailable</em>` : ""}</span>`).join("")}</div></div>` : ""}
				${p.note ? `<p class="dc-plan-note">${esc(p.note)}</p>` : ""}
			</div>`).join("")}</div>
		${info.plans_note ? `<p class="section-about">${esc(info.plans_note)}</p>` : ""}
	</section>`;
}

// newest suite first; inside one, the tiers in the board's order
function history(runs, index, from) {
	const groups = new Map();
	for (const r of [...runs].sort((a, b) => b.created.localeCompare(a.created))) {
		const s = suiteOf(r, index);
		if (!groups.has(s)) groups.set(s, []);
		groups.get(s).push(r);
	}
	return [...groups].map(([suite, rs], gi) => {
		rs.sort((a, b) => tierRank(a.tier) - tierRank(b.tier) || b.created.localeCompare(a.created));
		const live = rs.some(r => !r.archived);
		const open = live || rs.some(r => r.file === from);
		return `<details class="section dc-suite rise" style="--i:${gi * 3 + 4}"${open ? " open" : ""}>
			<summary class="section-head"><h2 class="keep">${esc(suite)}</h2>${live ? `<span class="dc-live">current</span>` : `<span class="dc-arch">archived</span>`}
				<span class="grow"></span><span class="count">${rs.length} run${rs.length === 1 ? "" : "s"}</span>${icon("down", 'class="dc-chev"')}</summary>
			<div class="dc-head"><span>tier</span><span>version</span><span></span><span>score</span><span>wrong</span><span>refused</span><span>date</span></div>
			<div class="dc-runs">${rs.map(r => {
				const p = pct(r.score), wrong = failures(r.totals), refused = r.totals.refused || 0;
				return `<a class="dc-run${r.file === from ? " on" : ""}" href="${resultHref(r)}">
					<span class="dc-tier">${esc(r.tier)}</span>
					<span class="dc-ver keep">${esc(r.version || "—")}</span>
					<span class="dc-bar"><i style="width:${p}%"></i></span>
					<span class="dc-pct">${fmtPct(p)}</span>
					<span class="dc-wrong${wrong ? " bad" : ""}">${wrong.toLocaleString()}</span>
					<span class="dc-wrong">${refused.toLocaleString()}</span>
					<span class="dc-date">${esc(shortDate(r.created))}</span></a>`;
			}).join("")}</div>
		</details>`;
	}).join("");
}

// versions in the order they first showed up on the board
function versions(runs) {
	const first = new Map();
	for (const r of [...runs].sort((a, b) => a.created.localeCompare(b.created)))
		if (r.version && !first.has(r.version)) first.set(r.version, r.created);
	if (!first.size) return `<p class="note">its results don't name a version.</p>`;
	return `<div class="dc-trail">${[...first].map(([v, at]) => `<span><b class="keep">${esc(v)}</b>${esc(shortDate(at))}</span>`).join("")}</div>`;
}

function page(name, info, runs, index) {
	const from = params.get("from") ? `${params.get("from")}.json` : null;
	const pricing = info?.pricing;
	const priceText = pricing ? [pricing.model, pricing.note].filter(Boolean).map(esc).join(" · ") : "";
	const by = people(info?.by);
	const sourceLink = safeUrl(info?.source) ? ext(info.source, host(info.source).replace(/^github\.com$/, "github")) : "";
	const sourceText = info?.open_source === false ? "closed source"
		: info?.open_source ? `open source${sourceLink ? ` · ${sourceLink}` : ""}` : sourceLink;
	// the discord is a button too, after the main ones
	const uses = [...(info?.use || []), ...(info?.discord ? [{ label: "discord", url: info.discord }] : [])].filter(u => safeUrl(u.url));
	const related = (info?.related || []).filter(n => index.results.some(r => r.decompiler === n));
	const live = runs.filter(r => !r.archived);
	const best = live.find(r => r.tier === "quick") || live[0];
	const suites = new Set(runs.map(r => suiteOf(r, index))).size;
	const back = from && runs.some(r => r.file === from) ? `<a class="btn ghost" href="result?r=${encodeURIComponent(params.get("from"))}">${icon("result")}back to the result</a>` : "";
	// the details card lists what's known; what isn't goes on one line under it
	const facts = [
		["home", "site", safeUrl(info?.site) && ext(info.site, host(info.site))],
		["discord", "discord", safeUrl(info?.discord) && ext(info.discord, "join the server")],
		["github", "source", sourceText],
		["tag", "pricing", priceText],
		["box", "how it runs", info?.access && esc(info.access)],
		["flask", "ai use", aiUse(info?.ai)],
		["shuffle", "fork of", info?.fork_of && forkChain(info.fork_of)],
		["clock", "api limits", info?.limits && esc(info.limits)],
		...(info?.links || []).filter(l => safeUrl(l.url)).map(l => ["link", l.label, ext(l.url, host(l.url))]),
	];
	const known = facts.filter(f => f[2]);
	const unknown = facts.filter(f => !f[2] && ["site", "source", "pricing", "how it runs", "ai use"].includes(f[1])).map(f => f[1]);
	const byline = [by && `by <b class="keep">${by}</b>`, info?.released && `released ${esc(info.released)}`].filter(Boolean).join(" · ");
	return `
		<div class="dc-hero rise">
			<h1 class="keep">${logoImg(info?.icon, "", "dc-icon")}${esc(name)}</h1>
			${byline ? `<div class="dc-byline">${byline}</div>` : ""}
			${info?.about ? `<p class="dc-lede">${esc(info.about)}</p>` : ""}
			${info?.story ? `<p class="dc-story">${esc(info.story)}</p>` : ""}
			${uses.length || back ? `<div class="dc-actions">${uses.map((u, i) => `<a class="btn${i ? "" : " accent"}" href="${esc(u.url)}" target="_blank" rel="noopener">${icon(u.label === "discord" ? "discord" : u.label === "github" ? "github" : "open")}${esc(u.label)}</a>`).join("")}${back}</div>` : ""}
		</div>
		<div class="result dc-page">
			<div class="sections">
				${plans(info)}
				${runs.length ? history(runs, index, from) : `<div class="empty rise">no official results under this name.</div>`}
			</div>
			<aside class="side fade">
				<div class="card edge">
					<div class="dc-stats">
						<div><b>${best ? fmtPct(pct(best.score)) : "—"}</b><span>${best ? `${esc(best.tier)}, current suite` : "no current run"}</span></div>
						<div><b>${runs.length}</b><span>official run${runs.length === 1 ? "" : "s"}</span></div>
						<div><b>${suites}</b><span>suite${suites === 1 ? "" : "s"}</span></div>
					</div>
				</div>
				${known.length || unknown.length ? `<div class="card">
					<h4>details</h4>
					${known.length ? `<div class="meta dc-facts">${known.map(([ic, label, v]) => `<div>${icon(ic)}${esc(label)}<span>${v}</span></div>`).join("")}</div>` : ""}
					${unknown.length ? `<p class="note">not listed yet: ${unknown.join(", ")}.</p>` : ""}
					${related.length ? `<p class="note">also on the board: ${related.map(n => `<a class="keep" href="decompiler?name=${encodeURIComponent(n)}">${esc(n)}</a>`).join(", ")}</p>` : ""}
				</div>` : ""}
				${runs.length ? `<div class="card"><h4>versions</h4>${versions(runs)}</div>` : ""}
				<p class="dc-edit">${info ? "something missing or wrong here?" : "nothing is listed about this decompiler yet."} it lives in <a href="${REPO}/blob/main/site/decompilers.json" target="_blank" rel="noopener"><code>site/decompilers.json</code></a>: a pull request fixes it.</p>
			</aside>
		</div>`;
}

// no name, or one with nothing on it: every decompiler on the board
function picker(names, index, profiles, error) {
	document.title = "rosetta · decompilers";
	main.innerHTML = `
		<div style="padding:30px 0 80px">
			${error ? `<p class="rise" style="color:var(--state-error)">${esc(error)}</p>` : ""}
			<div class="section-head rise"><h2>decompilers</h2></div>
			<div class="list">${names.map((n, i) => {
				const best = index.results.find(r => r.decompiler === n && !r.archived && r.tier === "quick");
				return `<a class="tile rise pass" style="--i:${i + 2};height:46px" href="decompiler?name=${encodeURIComponent(n)}">
					${logoImg(profiles[n]?.icon, "", "icon dc-pick-logo") || icon("chip", 'class="icon" style="fill:var(--accent)"')}
					<span class="name keep" style="font-family:var(--ui)">${esc(n)}</span>
					<span class="count" style="color:var(--text-muted);font-variant-numeric:tabular-nums">${best ? fmtPct(pct(best.score)) : ""}</span></a>`;
			}).join("")}</div>
		</div>`;
}

async function start() {
	const [profiles, index] = await Promise.all([fetchJSON("decompilers.json").catch(() => ({})), officialResults()]);
	const known = name => name !== "_about" && Object.hasOwn(profiles, name);
	const names = [...new Set([...index.results.filter(r => !r.archived).map(r => r.decompiler), ...Object.keys(profiles).filter(known)])].sort();
	const name = params.get("name");
	if (!name) return picker(names, index, profiles);
	const runs = index.results.filter(r => r.decompiler === name);
	const info = known(name) ? profiles[name] : null;
	if (!info && !runs.length) return picker(names, index, profiles, `nothing on the board is called ${name}.`);
	document.title = `${name} · rosetta`;
	main.innerHTML = page(name, info, runs, index);
}
start();
