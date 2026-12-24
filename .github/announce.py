#!/usr/bin/env python3
"""Posts Rosetta news to Discord webhooks. CI runs it after a push to main:

  announce.py scores BEFORE AFTER   official results that are new or changed between two commits
                                    (site/results/index.json), for the score-updates channel
  announce.py suite BEFORE AFTER    a new suite name, changed hand-written cases, or changed tier
                                    rules (tiers, their profiles, a *VERSION constant), for the
                                    benchmark-updates channel
  announce.py site BEFORE AFTER     what changed on the website (site/, not its results), for the
                                    general-updates channel
  announce.py message TEXT          a message written by hand (the workflow's manual run)

The webhook URL comes from DISCORD_WEBHOOK. Without one (a fork, or a local run) the payload is
printed instead of sent, which is also what --dry-run does."""

import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.request

SITE = "https://rosetta.wtf/"
REPO = "https://github.com/Scrensayol/rosetta"
ACCENT = 0xFF8AB4
ZERO = "0" * 40


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True)


def show(commit, path):
    """A file's text at a commit, or None when it isn't there."""
    r = git("show", f"{commit}:{path}")
    return r.stdout if r.returncode == 0 else None


def usable(commit):
    return commit and commit != ZERO and git("cat-file", "-e", f"{commit}^{{commit}}").returncode == 0


def failures(totals):
    # what the leaderboard's "wrong" column counts
    return totals.get("mismatch", 0) + totals.get("recompile_failed", 0) + totals.get("decompile_failed", 0)


def pct(score):
    return score["passed"] / score["total"] * 100 if score["total"] else 0.0


def placed(entry):
    """What the leaderboard sorts by: the ranking from rosetta-8 on (the passes, less half of one for
    every wrong output, private programs included), and the score before it."""
    k = entry.get("ranking")
    if not k or not k["total"]:
        return pct(entry["score"])
    return max(0.0, k["passed"] - k["wrong_costs"] * k["wrong"]) / k["total"] * 100


# the order tiers are posted in; the rest follow by name
TIERS = ["correct", "quick", "hostile", "recovery"]


def crash_check(tier, rows):
    """The malformed tier's results in one line: nearly everyone gets through all of it, so places
    in it would say nothing."""
    clean = [r for r in rows if r["score"]["passed"] == r["score"]["total"]]
    rest = sorted((r for r in rows if r not in clean), key=lambda r: (-placed(r), r["decompiler"]))
    lines = [f"a crash check, so no places. {len(clean)} of {len(rows)} got through all of it."]
    if rest:
        lines.append("crashed, hung or refused somewhere: " + ", ".join(f"[{r['decompiler']}]({page(r)}) ({r['score']['total'] - r['score']['passed']} of {r['score']['total']})" for r in rest))
    return "\n".join(lines)


def fmt_pct(v):
    # never round a miss up to 100%
    if v == 100:
        return "100%"
    return f"{min(v, 99.99):.2f}%"


def page(entry):
    return f"{SITE}result?r={entry['file'].removesuffix('.json')}"


def scores(before, after):
    old = json.loads(show(before, "site/results/index.json") or '{"results": [], "suites": {}}')
    new = json.loads(show(after, "site/results/index.json") or '{"results": [], "suites": {}}')
    was = {r["file"]: r for r in old["results"]}
    # results moved into an archive directory when the suite changed aren't news
    changed = [r for r in new["results"] if not r.get("archived") and was.get(r["file"], {}).get("sha256") != r["sha256"]]
    if not changed:
        print("no official result changed")
        return []

    def suite_name(index, entry):
        return index["suites"].get(entry["hash"], {}).get("name", "?")

    # one embed per suite and tier, ranked the way the leaderboard ranks
    groups = {}
    for r in changed:
        groups.setdefault((suite_name(new, r), r["tier"], r["hash"]), []).append(r)
    embeds = []
    for (suite, tier, hash), rows in sorted(groups.items(), key=lambda g: (g[0][0], TIERS.index(g[0][1]) if g[0][1] in TIERS else len(TIERS), g[0][1])):
        board = sorted(
            (r for r in new["results"] if r["hash"] == hash and not r.get("archived")),
            key=lambda r: (-placed(r), failures(r["totals"])),
        )
        ranked = any(r.get("ranking") for r in board)
        if ranked and tier == "malformed":
            embeds.append({
                "title": f"{suite} · {tier} tier",
                "url": f"{SITE}leaderboard?tier={tier}#board-band",
                "color": ACCENT,
                "description": crash_check(tier, rows)[:4000],
                "footer": {"text": f"{len(board)} on the board · {after[:7]}"},
            })
            continue
        lines = []
        for r in sorted(rows, key=board.index):
            rank = board.index(r) + 1
            who = f"**{r['decompiler']}**" + (f" {r['version']}" if r.get("version") else "")
            s = r["score"]
            t = r["totals"]
            if r.get("ranking"):
                failed = t.get("recompile_failed", 0) + t.get("decompile_failed", 0)
                counts = [(t.get("mismatch", 0), "wrong"), (failed, "failed"), (t.get("refused", 0), "refused"), (t.get("missed", 0), "not recovered")]
                line = (
                    f"#{rank} {who}: **{fmt_pct(placed(r))}** · score {s['passed']:,} / {s['total']:,}"
                    + "".join(f" · {n:,} {what}" for n, what in counts if n)
                    + f" · [result]({page(r)})"
                )
            else:
                line = (
                    f"#{rank} {who}: **{s['passed']:,} / {s['total']:,}** ({fmt_pct(pct(s))})"
                    f" · {failures(t):,} wrong · {t.get('refused', 0):,} refused · [result]({page(r)})"
                )
            # the hostile tier's hardest rewrite, passed in full
            x7 = (r.get("levels") or {}).get("x7")
            was_x7 = ((was.get(r["file"]) or {}).get("levels") or {}).get("x7")
            if x7 and x7["total"] and x7["passed"] == x7["total"] and not (was_x7 and was_x7["passed"] == was_x7["total"]):
                line += "\n**cleared x7**, the hardest rewrite: every round trip came back right"
            # the hard tier's top level, passed in full: the "can it run crysis" moment
            hard = tier.startswith("hard")
            x3 = hard and (r.get("levels") or {}).get("3")
            was_x3 = hard and ((was.get(r["file"]) or {}).get("levels") or {}).get("3")
            if x3 and x3["total"] and x3["passed"] == x3["total"] and not (was_x3 and was_x3["passed"] == was_x3["total"]):
                line += "\n**cleared x3.** everyone else still gets killed there"
            prev = was.get(r["file"])
            if prev and prev["hash"] == r["hash"]:
                delta = r["score"]["passed"] - prev["score"]["passed"]
                pv = f" {prev['version']}" if prev.get("version") and prev.get("version") != r.get("version") else ""
                place = f"{fmt_pct(placed(prev))}, score " if r.get("ranking") else ""
                line += f"\n-# was {place}{prev['score']['passed']:,}{pv} ({'+' if delta >= 0 else ''}{delta:,})"
            elif prev:
                line += f"\n-# first run on {suite}"
            lines.append(line)
        embeds.append({
            "title": f"{suite} · {tier} tier",
            "url": f"{SITE}leaderboard?tier={tier}#board-band",
            "color": ACCENT,
            "description": "\n".join(lines)[:4000],
            "footer": {"text": f"{len(board)} on the board · {after[:7]}"},
        })
    title = "new official result" if len(changed) == 1 else f"{len(changed)} new official results"
    # Discord takes at most 10 embeds and 6000 characters of embed text per message
    messages, size = [], 6000
    for e in embeds:
        n = len(e["title"]) + len(e["description"]) + len(e["footer"]["text"])
        if size + n > 5800 or len(messages[-1]["embeds"]) == 10:
            messages.append({"content": f"**{title}**" if not messages else "", "embeds": []})
            size = 0
        messages[-1]["embeds"].append(e)
        size += n
    return messages


SUITE_RE = re.compile(r'pub const SUITE: &str = "([^"]+)";')


def about(text):
    """A case's opening comment block as one line, like bench.rs's about()."""
    lines = []
    for line in text.splitlines():
        if not lines and line.startswith("--!"):
            continue
        if not line.startswith("--"):
            break
        lines.append(line[2:].strip())
    text = " ".join(l for l in lines if l)
    return text if len(text) <= 300 else text[:297] + "..."


TIER_RE = re.compile(r'Tier::(\w+) => "([a-z-]+)",')
VERSION_RE = re.compile(r'pub const (\w*VERSION): &str = "([^"]*)";')


# bench.rs's constants that pick programs for every tier
PROGRAMS_RE = re.compile(r"^(?:pub )?const (LUAU|MUTATION_SEED|FUZZ_START|POOL|KEPT|PRIVATE_KEPT|WRONG_COSTS|GAUNTLET)\b[^=]*=(.*?);$", re.M | re.S)
ARM_RE = re.compile(r"^(Tier::\w+(?: \| Tier::\w+)*) =>")


def rules(commit):
    """What decides a tier's programs and grading besides the cases: its name, the profiles it
    runs at (its arm of bench.rs's profiles(), comments left out), and every *VERSION constant,
    which is bumped when a tier's generator, transform or check changes."""
    bench = show(commit, "src/bench.rs") or ""
    names = dict(TIER_RE.findall(bench))
    start = bench.find("pub fn profiles(")
    end = bench.find("\n}\n", start)
    profiles, arm = {}, []
    for line in (bench[start:end] if start >= 0 else "").splitlines():
        line = line.strip()
        if not line or line.startswith("//"):
            continue
        m = ARM_RE.match(line)
        if m:
            arm = []
            for variant in m.group(1).split(" | "):
                profiles[names.get(variant.removeprefix("Tier::"), variant)] = arm
        arm.append(line)
    versions = {}
    for path in git("ls-tree", "-r", "--name-only", commit, "--", "src/").stdout.split():
        if path.endswith(".rs"):
            for name, value in VERSION_RE.findall(show(commit, path) or ""):
                versions[f"{os.path.splitext(os.path.basename(path))[0]}::{name}"] = value
    for name, value in PROGRAMS_RE.findall(bench):
        versions[f"bench::{name}"] = " ".join(value.split())
    return set(names.values()), profiles, versions


def rule_changes(before, after):
    old_tiers, old_profiles, old_versions = rules(before)
    new_tiers, new_profiles, new_versions = rules(after)
    lines = [f"new tier: **{t}**" for t in sorted(new_tiers - old_tiers)]
    lines += [f"tier gone: {t}" for t in sorted(old_tiers - new_tiers)]
    changed = sorted(t for t in old_tiers & new_tiers if old_profiles.get(t) != new_profiles.get(t))
    if changed:
        lines.append(f"profiles changed: {', '.join(changed)}")
    for k in sorted(set(old_versions) | set(new_versions)):
        if old_versions.get(k) != new_versions.get(k):
            old, new = old_versions.get(k, "-"), new_versions.get(k, "-")
            lines.append(f"`{k}` changed" if len(old) + len(new) > 120 else f"`{k}`: {old} → {new}")
    return lines


def suite(before, after):
    old_name = SUITE_RE.search(show(before, "src/bench.rs") or "")
    new_name = SUITE_RE.search(show(after, "src/bench.rs") or "")
    old_name = old_name and old_name.group(1)
    new_name = new_name and new_name.group(1)
    diff = git("diff", "--name-status", "--no-renames", before, after, "--", "cases/").stdout.split("\n")
    added, removed, modified = [], [], []
    for row in filter(None, diff):
        status, path = row.split("\t", 1)
        name = os.path.splitext(os.path.basename(path))[0]
        if status == "A":
            added.append((name, about(show(after, path) or "")))
        elif status == "D":
            removed.append(name)
        else:
            modified.append(name)
    changed_rules = rule_changes(before, after)
    if old_name == new_name and not (added or removed or modified or changed_rules):
        print("the suite didn't change")
        return []

    fields = []
    if added:
        lines = []
        for i, (n, a) in enumerate(added):
            line = f"**{n}**: {a[:157] + '...' if len(a) > 160 else a}" if a else f"**{n}**"
            more = f"\n…and {len(added) - i} more"
            if len("\n".join(lines + [line])) + len(more) > 1024:
                lines.append(more.strip())
                break
            lines.append(line)
        fields.append({"name": f"new cases ({len(added)})", "value": "\n".join(lines)})
    if modified:
        fields.append({"name": "changed cases", "value": ", ".join(modified)[:1024]})
    if removed:
        fields.append({"name": "removed cases", "value": ", ".join(removed)[:1024]})
    if changed_rules and old_name == new_name:
        fields.append({"name": "tier rules", "value": "\n".join(changed_rules)[:1024]})
    log = git("log", "--format=%s", f"{before}..{after}", "--", "cases/", "src/").stdout.strip()
    if log:
        fields.append({"name": "changes", "value": "\n".join(f"- {l}" for l in log.splitlines()[:12])[:1024]})

    if old_name != new_name:
        title = f"suite {new_name} is out"
        description = (
            f"it replaces {old_name}. scores on different suites ran different programs, so they don't compare: "
            f"official reruns on {new_name} go to the score updates channel as they land."
        )
    elif added or removed or modified:
        title = f"suite {new_name}: the cases changed"
        description = "the hand-written cases changed without a new suite name."
    else:
        title = f"suite {new_name}: tier rules changed"
        description = (
            "what a tier runs or how it grades changed without a new suite name: "
            "results from before belong to the tier's old fingerprint, so rerun those tiers to get back on the board."
        )
    return [{
        "content": f"**{title}**",
        "embeds": [{
            "title": title,
            "url": f"{REPO}/compare/{before[:12]}...{after[:12]}",
            "color": ACCENT,
            "description": description,
            "fields": fields,
            "footer": {"text": after[:7]},
        }],
    }]


def site(before, after):
    """One post for the commits that changed the website itself: each one's subject, and the
    "- " lines of its message as the details. Results are left out, the scores channel has them."""
    log = git("log", "--reverse", "--format=%h%x00%s%x00%b%x01", f"{before}..{after}", "--",
              "site/", ":(exclude)site/results/").stdout
    commits = [c.strip("\n").split("\0") for c in log.split("\x01") if c.strip()]
    if not commits:
        print("the site didn't change")
        return []
    parts = []
    for short, subject, body in commits:
        # a commit's own bullet points, joined back up where they wrapped
        bullets, cur = [], None
        for line in body.splitlines():
            if line.startswith("- "):
                cur = line[2:].strip()
                bullets.append(cur)
            elif cur is not None and line.startswith("  ") and line.strip():
                bullets[-1] += " " + line.strip()
            else:
                cur = None
        subject = re.sub(r"^site:\s*", "", subject)
        parts.append(f"**{subject}** [`{short}`]({REPO}/commit/{short})" + "".join(f"\n- {b}" for b in bullets))
    description = "\n\n".join(parts)
    if len(description) > 4000:
        description = description[:3990].rsplit("\n", 1)[0] + "\n…"
    return [{
        "content": "**site update**",
        "embeds": [{
            "title": "rosetta.wtf",
            "url": SITE,
            "color": ACCENT,
            "description": description,
            "footer": {"text": f"{len(commits)} change{'s' if len(commits) != 1 else ''} · {after[:7]}"},
        }],
    }]


def send(payloads, dry):
    url = os.environ.get("DISCORD_WEBHOOK", "").strip()
    for p in payloads:
        # names and versions come from result files: never let them ping anyone
        p["allowed_mentions"] = {"parse": []}
        if dry or not url:
            print(json.dumps(p, indent=2, ensure_ascii=False))
            continue
        req = urllib.request.Request(
            url,
            data=json.dumps(p).encode(),
            headers={"Content-Type": "application/json", "User-Agent": "rosetta-announce (github actions)"},
        )
        try:
            urllib.request.urlopen(req, timeout=20).read()
        except urllib.error.HTTPError as e:
            sys.exit(f"discord said {e.code}: {e.read().decode(errors='replace')[:300]}")
    if payloads and not dry and not url:
        print("DISCORD_WEBHOOK isn't set: printed instead of sent")


def main():
    args = [a for a in sys.argv[1:] if a != "--dry-run"]
    dry = len(args) != len(sys.argv) - 1
    if len(args) == 2 and args[0] == "message":
        send([{"content": args[1][:2000]}], dry)
        return
    if len(args) != 3 or args[0] not in ("scores", "suite", "site"):
        sys.exit(__doc__)
    kind, before, after = args
    if not usable(before) or not usable(after):
        print(f"no usable range {before}..{after} (a new branch or a rewritten history): nothing to compare")
        return
    before, after = (git("rev-parse", c).stdout.strip() for c in (before, after))
    send({"scores": scores, "suite": suite, "site": site}[kind](before, after), dry)


if __name__ == "__main__":
    main()
