// How a passing decompile reads next to the source it came from. Only passes are measured: a
// wrong decompile has no readability worth scoring. Every number compares the output with the
// original program, so a decompiler is never graded on style choices the original didn't make.

use std::{collections::BTreeSet, time::Duration};

use serde::Serialize;
use similar::{Algorithm, capture_diff_slices_deadline, get_diff_ratio};

use crate::{
    bytecode::Structure,
    lex::{self, Kind, Token},
};

#[derive(Clone, Debug)]
pub struct Quality {
    // 0..1, how much of the original's token sequence (names, numbers and strings stood in for
    // by their kind) the output keeps in order
    pub similarity: f64,
    pub tokens: (usize, usize),
    pub locals: (usize, usize),
    pub depth: (usize, usize),
    pub endless: (usize, usize),
    // elseifs written as an if inside an else
    pub else_ifs: (usize, usize),
    // what the output and the original are built out of, only where readable source is asked for. The
    // original's is what its bytecode has, since a loop the compiler unrolled was never seen. The
    // output's is the more of what it says and what it compiles to: a loop still counts when the
    // compiler unrolls it this time, and so does a helper it puts back that gets inlined again
    pub structure: Option<(Structure, Structure)>,
    // original names the output declares, out of the ones the bytecode carries: only at debug level
    // 2, and not a local the compiler folded away, whose name nobody was given
    pub names: Option<(usize, usize)>,
    // a few of the ones that didn't come back
    pub lost: Vec<String>,
    pub cpu: Duration,
}

fn shape<'a>(tokens: &[Token<'a>]) -> Vec<&'a str> {
    tokens
        .iter()
        .map(|t| match t.kind {
            Kind::Name => "n",
            Kind::Number => "0",
            Kind::Str => "s",
            Kind::Keyword | Kind::Op => t.text,
        })
        .collect()
}

// given: the local names in the bytecode the decompiler got, if it has any
pub fn measure(original: &str, output: &str, given: Option<&BTreeSet<String>>, cpu: Duration) -> Quality {
    let (a, b) = (lex::tokenize(original), lex::tokenize(output));
    let (sa, sb) = (shape(&a), shape(&b));
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    let ops = capture_diff_slices_deadline(Algorithm::Myers, &sa, &sb, Some(deadline));
    let similarity = get_diff_ratio(&ops, sa.len(), sb.len()) as f64;
    let (da, db) = (lex::declared(&a), lex::declared(&b));
    let names = given.map(|given| {
        let want = da.iter().map(|t| t.text).filter(|n| given.contains(*n)).collect::<BTreeSet<_>>();
        let have = db.iter().map(|t| t.text).collect::<BTreeSet<_>>();
        let lost = want.difference(&have).take(4).map(|n| n.to_string()).collect::<Vec<_>>();
        ((want.intersection(&have).count(), want.len()), lost)
    });
    let (names, lost) = names.unzip();
    let (na, nb) = (lex::nesting(&a), lex::nesting(&b));
    Quality {
        similarity,
        tokens: (b.len(), a.len()),
        locals: (db.len(), da.len()),
        depth: (nb.max, na.max),
        else_ifs: (nb.else_ifs, na.else_ifs),
        structure: None,
        endless: (lex::endless_loops(&b), lex::endless_loops(&a)),
        names,
        lost: lost.unwrap_or_default(),
        cpu,
    }
}

// The readability tier's bar, which a pass there has to clear as well: output no more than half
// again the original's size, no endless loops the original didn't have, nesting no more than two
// deeper, at least half the original's token shape in order, elseifs written as elseifs, nine in ten of
// its for loops of each kind, method calls and functions still being that, and at debug level 2
// nine in ten of its local names back, of the ones the bytecode has. None is about style the
// original didn't choose: each is something a reader has to undo by hand
// Bump when the bar moves: the readability tier's fingerprint includes it
pub const READABLE_VERSION: &str = "readable-3: 1.5x tokens, endless, depth+2, 50% shape, elseifs, 90% of loops, methods, functions and names that can run";

pub fn readable(q: &Quality) -> Result<(), String> {
    let (out, orig) = q.tokens;
    if out * 2 > orig * 3 {
        return Err(format!("readability: {out} tokens, the original has {orig}"));
    }
    if q.endless.0 > q.endless.1 {
        return Err(format!("readability: {} endless loops, the original has {}", q.endless.0, q.endless.1));
    }
    if q.depth.0 > q.depth.1 + 2 {
        return Err(format!("readability: nested {} deep, the original {}", q.depth.0, q.depth.1));
    }
    if q.similarity < 0.5 {
        return Err(format!("readability: {:.0}% of the original's shape", q.similarity * 100.0));
    }
    if q.else_ifs.0 > q.else_ifs.1 {
        return Err(format!("readability: {} elseifs written as an if in an else, the original has {}", q.else_ifs.0, q.else_ifs.1));
    }
    if let Some((out, orig)) = q.structure {
        for (what, have, want) in [
            ("numeric for loops", out.numeric, orig.numeric),
            ("for-in loops", out.generic, orig.generic),
            ("method calls", out.methods, orig.methods),
            ("functions", out.functions, orig.functions),
        ] {
            if have * 10 < want * 9 {
                return Err(format!("readability: {have} of the original's {want} {what}"));
            }
        }
    }
    if let Some((have, want)) = q.names
        && have * 10 < want * 9
    {
        return Err(format!("readability: {have} of the {want} local names in the bytecode, not {}", q.lost.join(", ")));
    }
    Ok(())
}

// One decompiler over a set of round trips. Ratios are output over original, averaged
// geometrically so a big program doesn't drown the small ones
#[derive(Serialize, Clone, Debug)]
pub struct Summary {
    pub round_trips: usize,
    // mean, 0..100
    pub similarity: f64,
    pub size: f64,
    pub locals: f64,
    // mean of output depth minus original depth
    pub nesting: f64,
    // endless loops the output adds over the original's, in total
    pub endless: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub names: Option<f64>,
    pub cpu_ms_median: f64,
    pub cpu_ms_total: f64,
}

impl Summary {
    pub fn of(qualities: &[&Quality]) -> Summary {
        let n = qualities.len().max(1) as f64;
        let geo = |f: &dyn Fn(&Quality) -> (usize, usize)| {
            (qualities.iter().map(|q| {
                let (out, orig) = f(q);
                ((out + 1) as f64 / (orig + 1) as f64).ln()
            }).sum::<f64>() / n).exp()
        };
        let (found, total) = qualities.iter().filter_map(|q| q.names).fold((0, 0), |(f, t), (a, b)| (f + a, t + b));
        let mut cpu = qualities.iter().map(|q| q.cpu.as_secs_f64() * 1000.0).collect::<Vec<_>>();
        cpu.sort_by(f64::total_cmp);
        Summary {
            round_trips: qualities.len(),
            similarity: qualities.iter().map(|q| q.similarity).sum::<f64>() / n * 100.0,
            size: geo(&|q| q.tokens),
            locals: geo(&|q| q.locals),
            nesting: qualities.iter().map(|q| q.depth.0 as f64 - q.depth.1 as f64).sum::<f64>() / n,
            endless: qualities.iter().map(|q| q.endless.0.saturating_sub(q.endless.1)).sum(),
            names: (total > 0).then(|| found as f64 / total as f64 * 100.0),
            cpu_ms_median: cpu.get(cpu.len() / 2).copied().unwrap_or(0.0),
            cpu_ms_total: cpu.iter().sum(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_output_scores_perfectly() {
        let src = "local function add(a, b)\n\treturn a + b\nend\nprint(add(1, 2))\n";
        let given = ["add", "a", "b"].map(String::from).into();
        let q = measure(src, src, Some(&given), Duration::ZERO);
        assert_eq!(q.similarity, 1.0);
        assert_eq!(q.names, Some((3, 3)));
        assert_eq!(q.depth, (1, 1));
    }

    #[test]
    fn renamed_output_keeps_shape_but_loses_names() {
        // (y was folded away: its name isn't in the bytecode, so nobody is asked for it)
        let given = ["x".to_string()].into();
        let q = measure("local x, y = 1, 2 print(x)", "local v1, v2 = 1, 2 print(v1)", Some(&given), Duration::ZERO);
        assert_eq!(q.similarity, 1.0);
        assert_eq!(q.names, Some((0, 1)));
    }
}
