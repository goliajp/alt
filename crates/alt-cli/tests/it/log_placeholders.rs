//! Every placeholder git's manual lists for a format, filled in by `alt
//! log` as git fills it in: over a history with tags, a merge, trailers,
//! a long body and a subject that is not all ASCII.

use crate::like_git::Pair;
use crate::twin::history;

/// [`history`] with two commits more: one with trailers and a body to
/// wrap, one with wide and combining characters in its subject.
fn told() -> Pair {
    let pair = history();
    pair.write("w", "w\n");
    let message = "subj: a b/c..d  e\n\n\
                   body line one is fairly long so that it can wrap around at some column\n\
                   second\n\n\
                   Signed-off-by: A <a@e>\n\
                   Reviewed-by: B\n  <b@e>\n\
                   (cherry picked from commit 1234)\n";
    pair.commit_all_at(message, 1_700_000_020);
    pair.write("x", "x\n");
    pair.commit_all_at("feat: 日本語 wide e\u{301}\n\nbody\n", 1_700_000_021);
    pair
}

const FORMATS: [&str; 47] = [
    "%d|%D|",
    "%m|%e|%f|",
    "%N|",
    "%GG|%G?|%GS|%GK|%GF|%GP|%GT|",
    "%gD|%gd|%gn|%gN|%ge|%gE|%gs|",
    "%al|%aL|%cl|%cL|%aN|%aE|%cN|%cE",
    "%ar|%cr",
    "%ah|%ch",
    "%Cred%s%Creset|%C(bold red)x%C(reset)|%C(auto)%h|%Cgreenx%Cbluex|%C(auto,red)y",
    "%C(always,bold red)x%C(always,reset)|%C(always,red bold ul)a%C(always,#ff0000 blue)b",
    "%C(always,7 reverse)c%C(always,brightred nobold)d%C(always,normal)e%C(always,default red)f",
    "%C(always,#f0a)g%C(always,200 17)h%C(always,reset bold)i%C(always,no-dim italic strike blink)j",
    "[%<(20)%s]|[%<(5,trunc)%s]|[%<(5,ltrunc)%s]|[%<(6,mtrunc)%s]",
    "[%>(30)%s]|[%>(5)%an]|[%><(30)%s]|[%>>(30)%s]",
    "[%<(12,trunc)%s]|[%<(13,ltrunc)%s]|[%<(14,mtrunc)%s]|[%><(13)%f]",
    "x%<|(40)%s|%>|(60)%an|%><|(90)%h|",
    "a    %>>(4)%s|b %>>(40)%an|%>>|(70)%f|",
    "%<(10)%C(always,red)%s%C(always,reset)|%<(4)%Cred%an|",
    "[%<(3)%d]|[%<(40,trunc)%d]|[%>(8)%ct]|[%<(1)%h]|[%<(2,trunc)%s]",
    "%w(30,2,4)%b%w()x",
    "%w(20)%s %s|%w(0,3,5)%B%w(1)%b",
    "%w(72,4,8)%b%n%w(10,0,2)%s|%w(,1)q",
    "%+b|%-b|% b|%+N|%-N|% N|% s",
    "x%n%n%-e|%n%+e|% e|",
    "%(trailers)|",
    "%(trailers:key=Reviewed-by)|%(trailers:key=Reviewed-by,valueonly)|",
    "%(trailers:only,unfold,separator=%x2C)|%(trailers:unfold)|%(trailers:only=no)|",
    "%(trailers:key=signed-off-by,keyonly)|%(trailers:key_value_separator=%x3D)|",
    "%(trailers:key=Signed-off-by:,key=reviewed-by,unfold=true,separator=; )|",
    "%(trailers:only=false,separator=%n--%n)|%(trailers:valueonly,unfold)|%(trailers:keyonly=on)",
    "%(decorate)|%(decorate:prefix=<,suffix=>,separator=;,pointer=->,tag=T:)|",
    "%(decorate:prefix=,suffix=%x29)|%(decorate:tag=)|%(decorate:separator=%n)",
    "%Q|%(nonsense)|%C(nonsense)|%x|%<(|%z|%",
    "[%az|%cq|%a)]",
    "%+Q|%-Q|% Q|%+w(10)|",
    "[%<(5)%Q]|[%>(0)%s]|[%<(x)%s]|[%<(5,bogus)%s]|[%<(4",
    "%(trailers:nonsense)|%(trailers:key)|%(decorate:nonsense=1)|%(trailers|%w(1,2|%w(a)|",
    "%x4|%xg0|%C(|%Cyellow|%w|%<|%>|%>>|%><",
    "%<(20x)%an|%w(30,x)%s|%w(3,,5)%s|%w(99999)%s|%<(99999)%s|",
    "%s%x00%b%x1f%B%x1e",
    "%<|(-1)%an|%>|(-70)%an|%<(-3)%an|",
    "%ad|%at|%ai|%aI|%as|%aD|%cd|%ct|%ci|%cI|%cs|%cD",
    "%H|%h|%T|%t|%P|%p",
    "%an|%ae|%cn|%ce|%s|%b|%B",
    "%(describe)|%(describe:tags)|%(describe:abbrev=4)|%(describe:match=v*)|",
    "%(describe:tags=no,abbrev=12)|%(describe:exclude=ann)|%(describe:abbrev=0,tags)|",
    "%(describe:match=nothing)|%(describe:abbrev=x)|%(describe:match=)|%(describe:tags,exclude=v*,match=*n*)",
];

#[test]
fn every_placeholder_is_filled_in_as_git_fills_it_in() {
    let pair = told();
    for format in FORMATS {
        pair.same(&["log", &format!("--format={format}")]);
        pair.same(&["log", "-2", &format!("--pretty=format:{format}")]);
        pair.same(&["show", "-s", &format!("--format={format}"), "main~3"]);
    }
}

/// The edges of the placeholders: widths of nothing and of more than a
/// line, a byte half written, a placeholder cut short, and options that
/// are empty or given twice.
const EDGES: [&str; 20] = [
    "[%<(0)%s]|[%<(1)%s]|[%<(1,trunc)%s]|[%<(2,ltrunc)%s]|[%<(3,mtrunc)%s]",
    "[%>(0)%s]|[%>(300)%h]|[%><(1)%s]|[%><(200)%an]",
    "[%<|(0)%s]|[%<|(1)%s]|[%>|(1)%s]|[%>>|(2)%s]",
    "[%<(-5)%s]|[%<(x)%s]|[%<()%s]|[%<(5,)%s]|[%<(5%s",
    "ab%>>(1)%s|abcdef%>>(3)%s|   %>>(9)%s",
    "%w(0)%b|%w(1)%s|%w(1,0,0)%s|%w(5,9,9)%s",
    "%w(,,)%s|%w(3,4)%s|%w(x)%s|%w(10,2,3,4)%s|%w(10%s",
    "%x00|%x7f|%x80|%xff|%xFF|%x4|%xzz|%x|%x4g",
    "%|%%|%%%|%%s|%n%n|%",
    "%h%x09%s%x0a%an",
    "%a|%c|%G|%g|%C|%(|%)|%<|%>|%w",
    "%Cnothing%s|%Credx%Cresetx|%C()%s|%C(always)%s|%C(always,)%s",
    "%C(always,bold bold red)a|%C(always,red red)b|%C(always,255 0)c|%C(always,256)d",
    "%(trailers:key=Signed-off-by,valueonly,separator=%x2C )|%(trailers:key=)|%(trailers:only=no)",
    "%(trailers:separator=)|%(trailers:key=reviewed-by,key=signed-off-by,keyonly)|%(trailers:unfold=false,only)",
    "%(trailers:nothing)|%(trailers|%(trailers:)",
    "%(decorate:prefix=[,suffix=],separator=;,pointer=>)|%(decorate:)|%(decorate:tag=,prefix=)",
    "%(decorate:prefix=%x28)|%(decorate:nothing=1)|%(decorate",
    "%(describe:abbrev=1)|%(describe:abbrev=41)|%(describe:abbrev=-1)|%(describe:tags=maybe)",
    "%+s|%-s|% s|%+|%-|% |%+%|%-n|% n",
];

#[test]
fn the_edges_of_the_placeholders_are_as_in_git() {
    let pair = told();
    let mut differing = String::new();
    for format in EDGES {
        let format = format!("--format={format}");
        differing.extend(pair.differs(&["log", "-3", &format]));
        differing.extend(pair.differs(&["show", "-s", &format, "main~3"]));
    }
    assert!(differing.is_empty(), "{differing}");
}

#[test]
fn a_commit_is_named_by_what_the_log_started_from() {
    let pair = told();
    let named: [&[&str]; 9] = [
        &["log", "--format=%S %s"],
        &["log", "--format=%S", "main~3"],
        &["log", "--format=%S", "main~4..side"],
        &["log", "--format=%S", "main~7.."],
        &["log", "--format=%S|%d", "v1"],
        &["show", "-s", "--format=%S", "v1"],
        &["show", "-s", "--format=%S %D"],
        &["rev-list", "--format=%S|%N|%d|%D", "-n", "3", "main"],
        &[
            "rev-list",
            "--format=%ar|%m|%(decorate:tag=)|%<(9,trunc)%s",
            "main",
            "^side",
        ],
    ];
    for args in named {
        pair.same(args);
    }
}

#[test]
fn what_git_refuses_in_a_format_is_refused() {
    let pair = told();
    let refused = [
        "--format=%C(always,nonsense)",
        "--format=%C(always,red green blue)",
    ];
    for format in refused {
        pair.same_failure(&["log", "-1", format], 128);
    }
}

#[test]
fn a_commit_of_two_starts_is_named_by_the_one_that_leads_to_it() {
    let pair = told();
    let ranges = [
        "main...side",
        "side...main",
        "main~2...side",
        "side...",
        "...side",
        "v1...main",
        "main...main",
        "main~3...side",
        "main~5...side",
        "main~7...side",
    ];
    let mut of_both = false;
    for range in ranges {
        pair.same(&["log", "--format=%S %s", range]);
        pair.same(&["log", "--format=%S %h", "--first-parent", range]);
        let names = pair.same(&["log", "--format=%S", range]);
        let told: std::collections::BTreeSet<&str> = names.lines().collect();
        of_both |= told.len() == 2;
    }
    assert!(of_both, "no range has commits of both its sides");
}
