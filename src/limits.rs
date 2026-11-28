// The limits section: programs at the sizes where Luau's bytecode changes shape, written out by code
// because they're too big to keep as files. Past 32767 constants a load is LOADKX with the index in
// an AUX word; past 1023 constants a global can't be a GETIMPORT; a jump past 32767 instructions
// needs JUMPX; a function can close over 200 upvalues; a constructor of thousands of items is set
// in batches; a concatenation of 100 operands is one CONCAT over 100 registers. Real scripts reach
// all of these (big generated data tables, long hand-unrolled code), and few decompilers have met
// them.

pub const LIMITS_VERSION: &str = "limits-1";

pub struct Limit {
    pub name: &'static str,
    pub about: &'static str,
    pub source: String,
}

pub fn programs() -> Vec<Limit> {
    vec![
        Limit {
            name: "limits_constants",
            about: "33,000 distinct constants in one function: the later ones load with LOADKX, and globals used after them can't be GETIMPORT",
            source: constants(),
        },
        Limit {
            name: "limits_jumps",
            about: "branch and loop bodies longer than 32,767 instructions, which the compiler reaches with JUMPX",
            source: jumps(),
        },
        Limit { name: "limits_upvalues", about: "a closure over 190 upvalues, changing them, and a chain of 60 nested closures", source: upvalues() },
        Limit { name: "limits_nesting", about: "100 nested ifs, 40 nested loops and a 50-deep table constructor", source: nesting() },
        Limit {
            name: "limits_constructors",
            about: "a 5,000-item constructor ending in a call's values, a 600-key one, and one mixing both",
            source: constructors(),
        },
        Limit {
            name: "limits_strings",
            about: "a 70 KB string constant, every byte value, and one concatenation of 100 operands",
            source: strings(),
        },
    ]
}

fn constants() -> String {
    let mut s = String::from("local function big()\n\tlocal t = {\n");
    for i in 0..33000 {
        // half strings, half numbers that aren't small integers (those load with LOADN)
        if i % 2 == 0 {
            s.push_str(&format!("\t\t\"k{i}\",\n"));
        } else {
            s.push_str(&format!("\t\t{i}.5,\n"));
        }
    }
    s.push_str("\t}\n");
    // constants first used past index 32767 and past 1023
    s.push_str("\tlocal late = { \"late-a\", \"late-b\", 12345.25 }\n");
    s.push_str("\tlocal sum, chars = 0, 0\n");
    s.push_str("\tfor i, v in t do\n\t\tif type(v) == \"number\" then sum += v else chars += #v end\n\tend\n");
    s.push_str("\treturn #t, t[1], t[32768], t[33000], sum, chars, late[1], late[3], math.floor(sum / 7), string.upper(late[2])\nend\n");
    s.push_str("print(big())\n");
    s
}

fn jumps() -> String {
    let mut s = String::from("local function long(flag, rounds)\n\tlocal x = 7\n\tif flag then\n");
    for i in 0..17000 {
        s.push_str(&format!("\t\tx = x * {} % 1000003\n", 3 + i % 5));
    }
    s.push_str("\telse\n\t\tx = -1\n\tend\n\tlocal y, n = 1, 0\n\twhile n < rounds do\n\t\tn += 1\n");
    for i in 0..17000 {
        s.push_str(&format!("\t\ty = (y + {}) * 3 % 999983\n", i % 11));
        if i == 8000 {
            s.push_str("\t\tif y == -1 then break end\n");
        }
    }
    s.push_str("\tend\n\treturn x, y, n\nend\n");
    s.push_str("print(long(true, 2))\nprint(long(false, 1))\nprint(long(true, 0))\n");
    s
}

fn upvalues() -> String {
    let mut s = String::from("local function make()\n");
    for chunk in 0..10 {
        let names = (0..19).map(|j| format!("u{}", chunk * 19 + j)).collect::<Vec<_>>();
        let values = (0..19).map(|j| ((chunk * 19 + j) * 3 % 17).to_string()).collect::<Vec<_>>();
        s.push_str(&format!("\tlocal {} = {}\n", names.join(", "), values.join(", ")));
    }
    s.push_str("\treturn function(k)\n");
    s.push_str("\t\tlocal sum = 0\n");
    for i in 0..190 {
        s.push_str(&format!("\t\tu{i} += k\n\t\tsum += u{i} * {}\n", i % 7 + 1));
    }
    s.push_str("\t\treturn sum, u0, u189\n\tend\nend\n");
    s.push_str("local f = make()\nprint(f(1))\nprint(f(2))\nprint(make()(0))\n");
    // a chain of nested closures, each reaching the outermost local
    s.push_str("local root = 1\nlocal function chain()\n");
    for d in 0..60 {
        s.push_str(&format!("{}local function c{d}()\n{}root += 1\n", "\t".repeat(d + 1), "\t".repeat(d + 2)));
    }
    // the innermost returns, and every other returns what the one inside it returns, plus one
    s.push_str(&format!("{}return root + 59\n", "\t".repeat(61)));
    for d in (0..60).rev() {
        s.push_str(&format!("{}end\n", "\t".repeat(d + 1)));
        if d > 0 {
            s.push_str(&format!("{}return c{d}() + 1\n", "\t".repeat(d + 1)));
        }
    }
    s.push_str("\treturn c0()\nend\nprint(chain(), chain(), root)\n");
    s
}

fn nesting() -> String {
    let mut s = String::from("local function deep(n)\n\tlocal path = {}\n");
    for d in 0..100 {
        s.push_str(&format!("{}if n % {} ~= {} then\n{}table.insert(path, {d})\n", "\t".repeat(d + 1), d % 7 + 2, d % 3, "\t".repeat(d + 2)));
    }
    for d in (0..100).rev() {
        s.push_str(&format!("{}end\n", "\t".repeat(d + 1)));
    }
    s.push_str("\treturn #path, path[#path]\nend\nfor n = 0, 5 do print(deep(n)) end\n");
    s.push_str("local count = 0\n");
    for d in 0..40 {
        s.push_str(&format!("{}for i{d} = 1, {} do\n", "\t".repeat(d), if d < 3 { 2 } else { 1 }));
    }
    s.push_str(&format!("{}count += 1\n", "\t".repeat(40)));
    for d in (0..40).rev() {
        s.push_str(&format!("{}end\n", "\t".repeat(d)));
    }
    s.push_str("print(count)\nlocal t = ");
    for d in 0..50 {
        s.push_str(&format!("{{ d = {d}, "));
    }
    s.push_str("\"bottom\"");
    for _ in 0..50 {
        s.push_str(" }");
    }
    s.push_str("\nlocal depth, at = 0, t\nwhile type(at) == \"table\" do depth += 1 at = at[1] end\nprint(depth, at, t[1][1].d)\n");
    s
}

fn constructors() -> String {
    let mut s = String::from("local function tail() return \"t1\", \"t2\", \"t3\" end\nlocal arr = {\n");
    for i in 0..5000 {
        s.push_str(&format!("\t{},\n", i * 7 % 101));
    }
    s.push_str("\ttail(),\n}\nlocal sum = 0\nfor _, v in arr do if type(v) == \"number\" then sum += v end end\n");
    s.push_str("print(#arr, arr[1], arr[5000], arr[5001], arr[5003], sum)\nlocal map = {\n");
    for i in 0..600 {
        s.push_str(&format!("\tkey{i} = {},\n", i * 13 % 97));
    }
    s.push_str("}\nlocal total, keys = 0, 0\nfor k, v in map do keys += 1 total += v end\n");
    s.push_str("print(keys, total, map.key0, map.key599)\nlocal mixed = {\n");
    for i in 0..400 {
        if i % 3 == 0 {
            s.push_str(&format!("\tm{i} = {i},\n"));
        } else if i % 3 == 1 {
            s.push_str(&format!("\t[{}] = \"n{i}\",\n", i * 10));
        } else {
            s.push_str(&format!("\t{i},\n"));
        }
    }
    // (no #: with keys past the array part a border isn't unique)
    s.push_str("\ttail(),\n}\nprint(mixed.m0, mixed[10], mixed[3990], mixed[1], mixed[133], mixed[134], mixed[136])\n");
    s
}

fn strings() -> String {
    let mut s = String::from("local big = \"");
    for i in 0..7000 {
        s.push_str(&format!("{:09}|", i * 7919 % 1000003));
    }
    s.push_str("\"\nprint(#big, big:sub(1, 20), big:sub(-20), select(2, big:gsub(\"|\", \"|\")))\n");
    s.push_str("local bytes = \"");
    for b in 0..=255u32 {
        s.push_str(&format!("\\{b}"));
    }
    s.push_str("\"\nlocal check = 0\nfor i = 1, #bytes do check = (check * 31 + bytes:byte(i)) % 1000003 end\nprint(#bytes, check)\n");
    let parts = (0..100).map(|i| format!("p{}", i % 10)).collect::<Vec<_>>();
    s.push_str("local p0, p1, p2, p3, p4, p5, p6, p7, p8, p9 = \"a\", \"b\", 1, 2.5, \"c\", \"d\", 3, \"e\", \"f\", 4\n");
    s.push_str(&format!("local joined = {}\nprint(#joined, joined:sub(1, 30))\n", parts.join(" .. ")));
    s
}
