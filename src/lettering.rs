//! Shapes' own lettering: a stroke font, defined here and drawn with a pen.
//!
//! A picture that sets its words in whatever font the machine has is a different picture
//! on every machine, and a file that names a font depends on its reader having it. So the
//! letters are the app's own, the way a drawing office's were: each glyph is a skeleton —
//! the path a pen follows — and is drawn by stroking that path with a pen of some width.
//! Nothing is read from disk and no font library sets it; a word becomes filled outlines,
//! which every writer here already draws, so the PNG, the SVG and the PDF are one drawing.
//! (It is how Metafont makes type, and for the same reason.)
//!
//! The pen is flat, and it is held like one. It is widest going up and down and a little
//! narrower going across ([`CONTRAST`]). Where an arch springs from a stem, or a bowl
//! closes on one, the stroke is thin at the join and swells away from it — on one side
//! only ([`THIN`]): its inside edge, the counter's, is the rounded box it would be
//! anyway, and its outside edge dips in to the stem and sweeps out again, which leaves a
//! notch at the stem's corner. That is how a grotesque keeps a join from clotting, and
//! it reads as the swoop of a written line. (Both edges were drawn in once, and the
//! join was a cone.) A bowl springs from inside its stem as an arch does, and comes
//! back into it, so its counter is round at the stem and its outside rounder. The end of a curve is cut across the way the curve is going there,
//! which is at a slant. The letters stand between ruled lines: a
//! slanting stroke that ends on one is cut along it, and so is a point that reaches one,
//! so an A's feet and its apex are flat ([`STEEP`]). A dot is a rounded square. A stroke ends cut square, a corner it turns is mitred to a point, and
//! a point too sharp to keep is cut blunt ([`outline`]) — the hard edges of a printed
//! grotesque. (It was a round pen first, as a lettering guide's is: every end a half
//! circle and every dot a ball, and the page read as soft.) So a stroke is not handed on
//! as a line to be drawn with someone else's idea of an end: it is turned into its own
//! outline here, and that is what is filled.
//!
//! One set of skeletons is the whole family. The pen's width is the weight; setting the
//! skeletons narrower is the condensed cut; giving every glyph the same advance is the
//! mono cut. The letters are built from what the diagrams are built from — straight
//! strokes, and the rounded corner of a box — which is what makes them this tool's and
//! nobody else's: an `o` is a rounded box, an `n` a stem and a corner.
//!
//! The skeletons are [`GLYPHS`], in a notation small enough to read: see [`parse`].

use std::collections::HashMap;
use std::sync::OnceLock;

#[cfg(test)]
use crate::export::{Item, Picture};

/// The skeletons. A line is a glyph: what it is, how wide it is, and its strokes, `|`
/// between them. Units: the baseline is 0, the x-height 5, capitals and ascenders 7,
/// descenders −2; ten units are the type's size.
///
/// A stroke is the points a pen passes through, `x,y`. `r1.6:` before them rounds every
/// corner the pen turns with that radius — the corner of a rounded box — and `x,y:0.5`
/// gives one corner its own (`:0` leaves it sharp). A trailing `z` closes the stroke. A
/// stroke of one place, written twice, is a dot. A `~` before a stroke's first place or
/// after its last says that end joins another stroke — it stops on that one's middle and
/// is not carried past it — and `~~` that it thins into the join as well, on its outer side.
///
/// A name is the character, or a word for the few a line of this cannot hold (`space`,
/// `bar`, `hash`), for a mark an accented letter is composed with (`acute`…), and
/// `name.mono` for the skeleton the mono cut uses in place of a narrow one.
const GLYPHS: &str = "
space 2.2 |
notdef 3.6 | r0.5: 0,0 0,7 3.6,7 3.6,0 z

A 5.2 | 0,0 2.6,7 5.2,0 | ~0.95,2.3 4.25,2.3~
B 4.6 | 0,0 0,7 | r1.5: ~0,7 4.2,7 4.2,3.8 0,3.8~ | r1.7: ~0,3.8 4.6,3.8 4.6,0 0,0~
C 4.6 | r1.9: 4.5,5.9 3.6,7:1.1 0,7 0,0 3.6,0:1.1 4.5,1.1
D 4.8 | 0,0 0,7 | r2.1: ~0,7 4.8,7 4.8,0 0,0~
E 4.2 | 4.2,7 0,7 0,0 4.2,0 | 0,3.7 3.6,3.7
F 4.0 | 4.0,7 0,7 0,0 | 0,3.7 3.4,3.7
G 4.8 | r1.9: 4.7,5.9 3.8,7:1.1 0,7 0,0 4.8,0 4.8,3.3:0 2.6,3.3
H 4.8 | 0,0 0,7 | 4.8,0 4.8,7 | 0,3.7 4.8,3.7
I 2.8 | 1.4,0 1.4,7 | 0,7 2.8,7 | 0,0 2.8,0
I.mono 3.4 | 1.7,0 1.7,7 | 0,7 3.4,7 | 0,0 3.4,0
J 3.8 | r1.9: 3.8,7 3.8,0 0,0 0,1.9
K 4.6 | 0,0 0,7 | 4.6,7 0.7,3.3 4.6,0
L 4.0 | 0,7 0,0 4.0,0
M 6.0 | 0,0 0,7 3,2.2 6,7 6,0
N 5.0 | 0,0 0,7 5,0 5,7
O 5.0 | r2.1: 0,0 0,7 5,7 5,0 z
P 4.6 | 0,0 0,7 | r1.7: ~0,7 4.6,7 4.6,3.3 0,3.3~
Q 5.0 | r2.1: 0,0 0,7 5,7 5,0 z | 3.0,1.6 5.0,-0.6
R 4.6 | 0,0 0,7 | r1.7: ~0,7 4.6,7 4.6,3.3 0,3.3~ | ~2.2,3.3 4.6,0
S 4.6 | r1.7: 4.5,5.9 3.6,7:1.1 0,7 0,3.6 4.6,3.6 4.6,0 1.0,0:1.1 0.1,1.1
T 4.8 | 0,7 4.8,7 | 2.4,7 2.4,0
U 4.8 | r2.0: 0,7 0,0 4.8,0 4.8,7
V 5.0 | 0,7 2.5,0 5,7
W 7.0 | 0,7 1.75,0 3.5,5 5.25,0 7,7
X 4.8 | 0,0 4.8,7 | 0,7 4.8,0
Y 5.0 | 0,7 2.5,3.4 5,7 | 2.5,3.4 2.5,0
Z 4.6 | 0,7 4.6,7 0,0 4.6,0

a 4.3 | r1.6: 0.4,4.2 1.1,5:0.9 3.8,5 3.8,0 | r1.25: ~3.8,2.6 0,2.6 0,0 3.8,0 3.8,1.25~~ | ~3.8,0 3.9,0
b 4.0 | 0,7 0,0 | r1.6: ~~0,3.4 0,5 4,5 4,0 0,0 0,1.6~~
c 3.8 | r1.6: 3.7,4.2 3.0,5:0.9 0,5 0,0 3.0,0:0.9 3.7,0.8
d 4.0 | 4,7 4,0 | r1.6: ~~4,3.4 4,5 0,5 0,0 4,0 4,1.6~~
e 4.0 | r1.6: 0,2.5 4,2.5:0.5 4,5 0,5 0,0 3.1,0:0.9 3.8,0.7
f 2.8 | r1.4: 2.8,7 1,7 1,0 | 0,5 2.6,5
g 4.2 | r1.5: 0.2,2.0 0.2,5 3.6,5 3.6,2.0 z | r1.15: 0,-2 0,0.5 4.2,0.5 4.2,-2 z | ~1.1,2.0 0.9,0.5~ | ~3.0,5 3.9,5
h 4.0 | 0,7 0,0 | r1.6: ~~0,3.4 0,5 4,5 4,0
i 0 | 0,0 0,5 | 0,6.8 0,6.8
i.mono 3.0 | 0.2,5 1.5,5 1.5,0 | 0,0 3,0 | 1.5,6.8 1.5,6.8
dotless 0 | 0,0 0,5
j 1.6 | r1.4: 1.6,5 1.6,-2 0,-2 | 1.6,6.8 1.6,6.8
k 3.8 | 0,7 0,0 | 3.8,5 0.6,2.4 3.8,0
l 1.2 | r1.2: 0,7 0,0 1.2,0
l.mono 3.0 | r1.3: 0.2,7 1.4,7:0 1.4,0 3,0
m 6.4 | 0,5 0,0 | r1.5: ~~0,3.5 0,5 3.2,5 3.2,0 | r1.5: ~~3.2,3.5 3.2,5 6.4,5 6.4,0
n 4.0 | 0,5 0,0 | r1.6: ~~0,3.4 0,5 4,5 4,0
o 4.0 | r1.7: 0,0 0,5 4,5 4,0 z
p 4.0 | 0,5 0,-2 | r1.6: ~~0,3.4 0,5 4,5 4,0 0,0 0,1.6~~
q 4.0 | 4,5 4,-2 | r1.6: ~~4,3.4 4,5 0,5 0,0 4,0 4,1.6~~
r 2.8 | 0,5 0,0 | r1.5: ~~0,3.4 0,5 2.8,5
s 3.6 | r1.25: 3.5,4.3 2.9,5:0.8 0,5 0,2.5 3.6,2.5 3.6,0 0.7,0:0.8 0.1,0.7
t 2.8 | r1.4: 1,7 1,0 2.8,0 | 0,5 2.6,5
u 4.0 | 4,5 4,0 | r1.6: ~~4,1.6 4,0 0,0 0,5
v 4.2 | 0,5 2.1,0 4.2,5
w 6.0 | 0,5 1.5,0 3,3.8 4.5,0 6,5
x 3.8 | 0,0 3.8,5 | 0,5 3.8,0
y 4.2 | 0,5 2.1,0~ | 4.2,5 1.26,-2
z 3.8 | 0,5 3.8,5 0,0 3.8,0

0 4.4 | r2.0: 0,0 0,7 4.4,7 4.4,0 z | ~1.3,2.2 3.1,4.8~
1 3.2 | ~0,5.5 1.6,7 1.6,0 | 0,0 3.2,0
2 4.4 | r1.9: 0,5.6 1.1,7:1.1 4.4,7 4.4,4.0 0,0:0 4.4,0
3 4.4 | r1.7: 0,5.6 1.1,7:1.1 4.4,7 4.4,3.7 1.4,3.7 | r1.8: 1.4,3.7 4.4,3.7 4.4,0 1.1,0:1.1 0,1.4
4 4.8 | 3.6,0 3.6,7 0,2.2 4.8,2.2
5 4.4 | 4.2,7 0.3,7 0.3,3.3 | r1.9: ~~0.3,2.9 0.3,4.4 4.4,4.4 4.4,0 1.1,0:1.1 0,1.4
6 4.4 | r2.0: 3.3,7 0,2.4:1.5 0,0 4.4,0 4.4,4.2 1.4,4.2:1.3 0.2,2.6~~
7 4.4 | 0,5.9 0,7 4.4,7 1.4,0
8 4.4 | r1.6: 0.3,3.8 0.3,7 4.1,7 4.1,3.8 z | r1.8: 0,0 0,3.8 4.4,3.8 4.4,0 z
9 4.4 | r2.0: 1.1,0 4.4,4.6:1.5 4.4,7 0,7 0,2.8 3.0,2.8:1.3 4.2,4.4~~

. 0 | 0,0 0,0
, 0.5 | 0.5,0 0,-1.3
: 0 | 0,0 0,0 | 0,3.6 0,3.6
; 0.5 | 0.5,0 0,-1.3 | 0.5,3.6 0.5,3.6
! 0 | 0,7 0,2.2 | 0,0 0,0
? 3.8 | r1.6: 0,5.4 0,7 3.8,7 3.8,3.9 1.9,3.9:0.8 1.9,2.2 | 1.9,0 1.9,0
' 0 | 0,7.2 0,5.6
\" 1.4 | 0,7.2 0,5.6 | 1.4,7.2 1.4,5.6
` 1.1 | 0,7.3 1.1,6.0
^ 3.4 | 0,4.6 1.7,7 3.4,4.6
~ 3.6 | 0,2.4 1,3.3 2.6,2.3 3.6,3.2
- 2.6 | 0,2.7 2.6,2.7
– 4.0 | 0,2.7 4,2.7
— 6.4 | 0,2.7 6.4,2.7
_ 4.4 | 0,-0.9 4.4,-0.9
+ 4.0 | 0,2.9 4,2.9 | 2,4.9 2,0.9
= 4.0 | 0,3.8 4,3.8 | 0,2.0 4,2.0
< 3.6 | 3.6,5 0,2.9 3.6,0.8
> 3.6 | 0,5 3.6,2.9 0,0.8
/ 3.2 | 0,-1 3.2,7.5
\\ 3.2 | 0,7.5 3.2,-1
bar 0 | 0,7.6 0,-1.6
( 1.8 | r1.6: 1.8,7.6 0,7.6 0,-1.6 1.8,-1.6
) 1.8 | r1.6: 0,7.6 1.8,7.6 1.8,-1.6 0,-1.6
[ 1.6 | 1.6,7.6 0,7.6 0,-1.6 1.6,-1.6
] 1.6 | 0,7.6 1.6,7.6 1.6,-1.6 0,-1.6
{ 2.4 | r0.9: 2.4,7.6 1.2,7.6 1.2,3.0:0.6 0,3.0 | r0.9: 0,3.0 1.2,3.0:0.6 1.2,-1.6 2.4,-1.6
} 2.4 | r0.9: 0,7.6 1.2,7.6 1.2,3.0:0.6 2.4,3.0 | r0.9: 2.4,3.0 1.2,3.0:0.6 1.2,-1.6 0,-1.6
hash 5.0 | 1.4,0 2.2,7 | 3.0,0 3.8,7 | 0.2,2.2 4.6,2.2 | 0.6,4.8 5,4.8
% 5.4 | 0,0 5.4,7 | r0.8: 0,4.6 0,7 1.8,7 1.8,4.6 z | r0.8: 3.6,0 3.6,2.4 5.4,2.4 5.4,0 z
& 4.8 | r1.5: 4.8,0 1,4.4:0 1,7 3.6,7 3.6,4.4:0 0,2.4:0 0,0 2.6,0 4.8,2.6:0
* 3.0 | 1.5,6.4 1.5,3.6 | 0.3,5.7 2.7,4.3 | 0.3,4.3 2.7,5.7
@ 6.0 | r1.1: 1.8,1.6 1.8,4.4 4.2,4.4 4.2,1.6 z | r2.4: 4.2,1.6 6,1.6:0.8 6,6.4 0,6.4 0,-0.6 4.6,-0.6
$ 4.6 | r1.7: 4.6,5.6 3.5,7:1.1 0,7 0,3.6 4.6,3.6 4.6,0 1.1,0:1.1 0,1.4 | 2.3,7.9 2.3,-0.9

· 0 | 0,2.7 0,2.7
… 3.6 | 0,0 0,0 | 1.8,0 1.8,0 | 3.6,0 3.6,0
× 3.4 | 0,1.2 3.4,4.6 | 0,4.6 3.4,1.2
→ 5.0 | 0,2.7 5,2.7 | 3.2,4.5 5,2.7 3.2,0.9
← 5.0 | 0,2.7 5,2.7 | 1.8,4.5 0,2.7 1.8,0.9
↑ 3.6 | 1.8,0.3 1.8,5.6 | 0,3.8 1.8,5.6 3.6,3.8
↓ 3.6 | 1.8,0.3 1.8,5.6 | 0,2.1 1.8,0.3 3.6,2.1
⚿ 5.2 | r0.9: 0,1.5 0,3.9 2.2,3.9 2.2,1.5 z | 2.2,2.7 5.2,2.7 | 4.0,2.7 4.0,1.5 | 5.2,2.7 5.2,1.5
ø 4.0 | r1.7: 0,0 0,5 4,5 4,0 z | 0.2,-0.5 3.8,5.5

acute 0 | -0.5,6.1 0.6,7.4
grave 0 | 0.5,6.1 -0.6,7.4
circ 0 | -1.1,6.1 0,7.3 1.1,6.1
uml 0 | -0.9,6.8 -0.9,6.8 | 0.9,6.8 0.9,6.8
tilde 0 | -1.4,6.3 -0.5,7.1 0.5,6.3 1.4,7.1
ring 0 | r0.65: -0.7,6.1 -0.7,7.5 0.7,7.5 0.7,6.1 z
cedilla 0 | 0,0 0.4,-0.9 -0.5,-1.7
";

/// The marks accented letters are made of: the letter, its base, the mark. The mark is
/// drawn over the middle of the base — higher over a capital — so the 60 accented letters
/// of Latin-1 cost seven skeletons and this list.
const COMPOSED: &[(&str, &str, &str)] = &[
    ("àèìòù", "aeiou", "grave"),
    ("áéíóúý", "aeiouy", "acute"),
    ("âêîôû", "aeiou", "circ"),
    ("äëïöüÿ", "aeiouy", "uml"),
    ("ãõñ", "aon", "tilde"),
    ("å", "a", "ring"),
    ("ç", "c", "cedilla"),
    ("ÀÈÌÒÙ", "AEIOU", "grave"),
    ("ÁÉÍÓÚÝ", "AEIOUY", "acute"),
    ("ÂÊÎÔÛ", "AEIOU", "circ"),
    ("ÄËÏÖÜ", "AEIOU", "uml"),
    ("ÃÕÑ", "AON", "tilde"),
    ("Å", "A", "ring"),
    ("Ç", "C", "cedilla"),
];

/// How far a mark is lifted over a capital: the capitals stand this much over the x-height.
const CAPITAL_LIFT: f64 = 2.0;
/// The type's size, in the skeletons' units.
const EM: f64 = 10.0;
/// How far the pen moves on past a glyph's skeleton, in units. The ink of two stems side
/// by side is this less the pen's width apart, and that is to be more than a stem is
/// wide: the gap is then the last thing to close as a sheet is looked at smaller.
///
/// (It was 1.5, which left 0.65 of a unit between two stems 0.85 wide, and less in the
/// bold and the condensed. A sheet zoomed out in a viewer kept its strokes a pixel wide
/// and lost the gaps: `di`, `tu` and `ri` ran into one another, and at ten pixels fewer
/// than half the letters of a line stood apart.)
///
/// The room is taken out of the letters and not added to the line: `SANS` and `NARROW`
/// went down as this went up, so that a line sets as wide as it did. A label is wrapped
/// by the screen's cells and then set in these letters, and a line that sets wider than
/// its cells runs out of its shape — the first widening did exactly that to every note.
const TRACK: f64 = 1.75;
/// How much narrower than drawn the sans sets the skeletons. They are drawn on a square
/// grid, which is a little wide for running text.
const SANS: f64 = 0.855;
/// How much narrower the condensed cut sets them, and its room between glyphs. Less
/// than a stem between two stems still: it was 0.76 and 1.3, and a letter any narrower
/// than this closes its own counters before the gap beside it opens (see `TRACK`).
const NARROW: f64 = 0.70;
const CONDENSED_TRACK: f64 = 1.5;
/// The least room a letter under a mark is given: an í's acute is wider than its stem,
/// and a row of them ran into one another.
const MARKED: f64 = 2.4;
/// The mono cut: every glyph's advance, and the widest a skeleton may be inside it — a
/// wider one (m, w, M, W) is set narrower to fit.
const MONO_ADVANCE: f64 = 6.0;
const MONO_WIDEST: f64 = 4.6;

/// The cuts: one set of skeletons, set three ways.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cut {
    Sans,
    Condensed,
    Mono,
}

/// The weights: the width of the pen, in units. The pictures set regular and bold so far;
/// the specimen sets all four.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Weight {
    Light,
    Regular,
    Medium,
    Bold,
}

impl Weight {
    fn pen(self) -> f64 {
        match self {
            Weight::Light => 0.62,
            Weight::Regular => 0.85,
            Weight::Medium => 1.08,
            // As heavy as leaves an e and an a their two counters open at the x-height:
            // heavier, and with their arms as long as they were, both read as rings.
            Weight::Bold => 1.28,
        }
    }
}

/// How a run of text is set.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Style {
    pub cut: Cut,
    pub weight: Weight,
}

impl Style {
    pub const fn new(cut: Cut, weight: Weight) -> Style {
        Style { cut, weight }
    }
}

/// A stroke as written: its corners, each with the radius it is rounded by, and whether
/// the pen comes back to where it began.
#[derive(Clone, Debug, PartialEq)]
struct Stroke {
    pts: Vec<(f64, f64, f64)>,
    closed: bool,
    /// Its first end and its last join another stroke: they stop on its middle.
    joins: (bool, bool),
    /// And thin into it.
    thins: (bool, bool),
}

#[derive(Clone, Debug, PartialEq)]
struct Glyph {
    width: f64,
    strokes: Vec<Stroke>,
}

/// Read the skeletons. A line that does not read is a mistake in this file, and says
/// which line: the table is the font, and a glyph quietly missing is a hole in a word.
fn parse(source: &str) -> HashMap<String, Glyph> {
    let mut glyphs = HashMap::new();
    for line in source.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut parts = line.split(" | ");
        let head = parts.next().unwrap_or_default().trim_end_matches(" |");
        let (name, width) = head.split_once(' ').unwrap_or_else(|| panic!("a glyph is a name and a width: {line:?}"));
        let width: f64 = width.trim().parse().unwrap_or_else(|_| panic!("{name}: its width is a number, not {width:?}"));
        let mut strokes = Vec::new();
        for stroke in parts.map(str::trim).filter(|s| !s.is_empty()) {
            let mut radius = 0.0;
            let mut pts = Vec::new();
            let mut closed = false;
            let mut joins = (false, false);
            let mut thins = (false, false);
            for word in stroke.split_whitespace() {
                if let Some(r) = word.strip_prefix('r').and_then(|r| r.strip_suffix(':')) {
                    radius = r.parse().unwrap_or_else(|_| panic!("{name}: a radius is a number, not {r:?}"));
                } else if word == "z" {
                    closed = true;
                } else {
                    let word = match (word.strip_prefix('~'), word.strip_suffix('~')) {
                        (Some(rest), _) => {
                            joins.0 = true;
                            thins.0 = rest.starts_with('~');
                            rest.trim_start_matches('~')
                        }
                        (_, Some(rest)) => {
                            joins.1 = true;
                            thins.1 = rest.ends_with('~');
                            rest.trim_end_matches('~')
                        }
                        _ => word,
                    };
                    let (at, own) = match word.split_once(':') {
                        Some((at, r)) => (at, Some(r.parse::<f64>().unwrap_or_else(|_| panic!("{name}: a corner's radius is a number, not {r:?}")))),
                        None => (word, None),
                    };
                    let (x, y) = at.split_once(',').unwrap_or_else(|| panic!("{name}: a place is x,y, not {word:?}"));
                    let num = |n: &str| n.parse::<f64>().unwrap_or_else(|_| panic!("{name}: {n:?} is not a number"));
                    pts.push((num(x), num(y), own.unwrap_or(radius)));
                }
            }
            strokes.push(Stroke { pts, closed, joins, thins });
        }
        glyphs.insert(name.to_string(), Glyph { width, strokes });
    }
    glyphs
}

fn glyphs() -> &'static HashMap<String, Glyph> {
    static TABLE: OnceLock<HashMap<String, Glyph>> = OnceLock::new();
    TABLE.get_or_init(|| parse(GLYPHS))
}

/// What a character is filed under in the table.
fn name_of(ch: char) -> String {
    match ch {
        ' ' | '\u{a0}' => "space".into(),
        '|' => "bar".into(),
        '#' => "hash".into(),
        c => c.to_string(),
    }
}

/// A character as skeletons to draw: its glyph, and the mark over it if it is composed.
/// The mono cut's own skeleton where it has one. A character with no skeleton is the
/// empty box — said, not skipped, so a word never closes up over a hole.
fn find(ch: char, cut: Cut) -> (&'static Glyph, Option<(&'static Glyph, f64)>) {
    let table = glyphs();
    let own = |name: &str| -> Option<&'static Glyph> {
        if cut == Cut::Mono
            && let Some(g) = table.get(&format!("{name}.mono"))
        {
            return Some(g);
        }
        table.get(name)
    };
    if let Some(g) = own(&name_of(ch)) {
        return (g, None);
    }
    for (letters, bases, mark) in COMPOSED {
        if let Some(at) = letters.chars().position(|c| c == ch) {
            let base = bases.chars().nth(at).unwrap_or('o');
            // An i under a mark has no dot of its own.
            let stem = if base == 'i' { "dotless".to_string() } else { name_of(base) };
            let lift = if base.is_uppercase() && *mark != "cedilla" { CAPITAL_LIFT } else { 0.0 };
            if let (Some(g), Some(m)) = (own(&stem), table.get(*mark)) {
                return (g, Some((m, lift)));
            }
        }
    }
    (&table["notdef"], None)
}

/// A stroke's corners rounded: the path the pen follows, in the skeleton's units.
///
/// Each corner is cut back along both its sides and joined by the arc that touches them —
/// a box's rounded corner. Two corners that want more of one side than there is share it
/// in proportion, so a short side makes two tight corners and never a kink.
///
/// A corner whose radius is under `tight` is left sharp: the inside of a curve tighter
/// than the pen is wide has no room to be a curve, and is the pen's own corner.
fn rounded(stroke: &Stroke, tight: f64) -> Vec<(f64, f64)> {
    let n = stroke.pts.len();
    if n < 3 {
        return stroke.pts.iter().map(|p| (p.0, p.1)).collect();
    }
    let at = |i: usize| (stroke.pts[i % n].0, stroke.pts[i % n].1);
    let len = |a: (f64, f64), b: (f64, f64)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
    // What each corner asks for along its sides: the tangent's length, and the half-angle.
    let mut asks: Vec<Option<(f64, f64)>> = vec![None; n];
    for (i, ask) in asks.iter_mut().enumerate() {
        if !stroke.closed && (i == 0 || i == n - 1) {
            continue;
        }
        let (a, b, c) = (at(i + n - 1), at(i), at(i + 1));
        let (la, lc) = (len(a, b), len(c, b));
        let r = stroke.pts[i].2;
        if r <= 0.0 || r < tight || la < 1e-9 || lc < 1e-9 {
            continue;
        }
        let (u, v) = (((a.0 - b.0) / la, (a.1 - b.1) / la), ((c.0 - b.0) / lc, (c.1 - b.1) / lc));
        let cos = (u.0 * v.0 + u.1 * v.1).clamp(-1.0, 1.0);
        let half = cos.acos() / 2.0;
        // Straight on, or doubled back: nothing to round.
        if half.tan().abs() < 1e-6 || (std::f64::consts::FRAC_PI_2 - half).abs() < 1e-6 {
            continue;
        }
        *ask = Some((r / half.tan(), half));
    }
    // A side shared by two corners is shared in proportion; a side that ends the stroke is
    // all its one corner's.
    let mut scale = vec![1.0f64; n];
    let sides = if stroke.closed { n } else { n - 1 };
    for i in 0..sides {
        let j = (i + 1) % n;
        let want = asks[i].map_or(0.0, |a| a.0) + asks[j].map_or(0.0, |a| a.0);
        let have = len(at(i), at(j));
        if want > have && want > 0.0 {
            let k = have / want;
            scale[i] = scale[i].min(k);
            scale[j] = scale[j].min(k);
        }
    }
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (i, ask) in asks.iter().enumerate() {
        let b = at(i);
        let Some((t, half)) = *ask else {
            out.push(b);
            continue;
        };
        let t = t * scale[i];
        let r = t * half.tan();
        let (a, c) = (at(i + n - 1), at(i + 1));
        let (la, lc) = (len(a, b), len(c, b));
        let (u, v) = (((a.0 - b.0) / la, (a.1 - b.1) / la), ((c.0 - b.0) / lc, (c.1 - b.1) / lc));
        let (start, end) = ((b.0 + u.0 * t, b.1 + u.1 * t), (b.0 + v.0 * t, b.1 + v.1 * t));
        // The arc's middle is along the corner's bisector, r / sin(half) from the corner.
        let bis = (u.0 + v.0, u.1 + v.1);
        let bl = (bis.0 * bis.0 + bis.1 * bis.1).sqrt().max(1e-9);
        let centre = (b.0 + bis.0 / bl * r / half.sin(), b.1 + bis.1 / bl * r / half.sin());
        let (a0, a1) = ((start.1 - centre.1).atan2(start.0 - centre.0), (end.1 - centre.1).atan2(end.0 - centre.0));
        // The short way round.
        let mut sweep = a1 - a0;
        while sweep > std::f64::consts::PI {
            sweep -= std::f64::consts::TAU;
        }
        while sweep < -std::f64::consts::PI {
            sweep += std::f64::consts::TAU;
        }
        let steps = ((sweep.abs() / (std::f64::consts::PI / 16.0)).ceil() as usize).max(2);
        for k in 0..=steps {
            let ang = a0 + sweep * k as f64 / steps as f64;
            out.push((centre.0 + r * ang.cos(), centre.1 + r * ang.sin()));
        }
    }
    if stroke.closed
        && let Some(first) = out.first().copied()
    {
        out.push(first);
    }
    out
}

/// How a glyph sits in a cut: how much narrower its skeleton is set, how far in from the
/// pen's place it starts, and how far the pen moves on after it — all in units.
fn fit(g: &Glyph, style: Style, marked: bool) -> (f64, f64, f64) {
    let heavier = (style.weight.pen() - Weight::Regular.pen()) * 0.6;
    // The room the glyph takes: its own width, or a mark's if that is more.
    let room = |narrow: f64| if marked { (g.width * narrow).max(MARKED * narrow) } else { g.width * narrow };
    match style.cut {
        Cut::Sans => (SANS, (room(SANS) - g.width * SANS) / 2.0, room(SANS) + TRACK + heavier),
        Cut::Condensed => (NARROW, (room(NARROW) - g.width * NARROW) / 2.0, room(NARROW) + CONDENSED_TRACK + heavier),
        Cut::Mono => {
            let narrow = if g.width > MONO_WIDEST { MONO_WIDEST / g.width } else { 1.0 };
            (narrow, (MONO_ADVANCE - g.width * narrow) / 2.0, MONO_ADVANCE)
        }
    }
}

/// How wide `text` sets at `size`: from the first glyph's edge to the last one's.
pub fn width(text: &str, size: f64, style: Style) -> f64 {
    let unit = size / EM;
    let mut pen = 0.0;
    let mut last = 0.0;
    for ch in text.chars() {
        let (g, mark) = find(ch, style.cut);
        let (narrow, inset, advance) = fit(g, style, mark.is_some());
        last = pen + 2.0 * inset + g.width * narrow;
        pen += advance;
    }
    // A mono run is as wide as its cells: that is what keeps columns of it in line.
    if style.cut == Cut::Mono { pen * unit } else { last * unit }
}

/// The width of the pen that draws `size` type at a weight, in the picture's own measure.
pub fn pen(size: f64, weight: Weight) -> f64 {
    weight.pen() * size / EM
}

/// How much tighter than the pen's half-width a corner may be and still be a curve.
const TIGHT: f64 = 1.2;
/// How far past a corner a mitre may reach, in half-widths of the pen, before the point
/// is cut blunt. A square corner reaches 1.41 and is kept; the apex of an A is not.
const MITRE: f64 = 1.45;
/// How long a stroke's last straight run must be, in units, for its end to be carried a
/// half-width past the skeleton. A stem or an arm is; the end of a curve is not — the
/// terminal of an e or an a, carried on, closes the letter's opening.
const STRAIGHT: f64 = 1.5;
/// How much narrower the pen is going across than going up and down: a tenth and a bit,
/// which is what a grotesque's horizontals are to its stems.
const CONTRAST: f64 = 0.13;
/// How much of its half-width a stroke's outer side keeps where it thins into a join;
/// and over how far, in units across, that side swells to the whole of it. It begins to
/// where the stroke comes out of the stem it joins — the stem's own half-width out from
/// its middle — so that what is seen there is the notch, whatever the weight. (Measured
/// across, from the stem, and not along the stroke: every stroke that thins springs from
/// inside its stem and curves away, and how far it has curved is how far out it is.)
const THIN: f64 = 0.1;
const SWELL: f64 = 1.2;
/// How nearly upright a slanting stroke must be — the sine of its slope — for its end to
/// be cut along the ruled line it ends on and not square across itself. A leg of an A
/// is; the arm of a `<` is not, and cut that way would end in a long sliver.
const STEEP: f64 = 0.6;
/// How many sides a dot is drawn with: enough to be smooth at a title's size.
const ROUND: usize = 32;
/// A turn sharper than this, in the cosine of its angle, is a corner; a gentler one is
/// the way round a curve.
const CORNER: f64 = 0.86;
/// The slit cut into the inside of a sharp join — where two strokes that both stand up
/// meet at less than a right angle: the legs of an A, a stem and the diagonal of an N.
/// How far it runs into the ink, as a part of the way from the inside corner to the
/// skeleton's, and as half-widths of the pen on top of that; and how far each side of
/// the corner its mouth opens, in half-widths. Ink pools in such a corner, on paper and
/// in the eye, and the slit is what keeps the join from reading as a blot.
const SLIT: (f64, f64) = (0.6, 0.3);
const SLIT_MOUTH: f64 = 0.16;
/// A dot's radius, in half-widths of the pen: a little more than the stroke, as a printed one is.
const DOT: f64 = 1.2;

/// A path a pen follows, placed in a picture.
struct Path {
    pts: Vec<(f64, f64)>,
    /// It comes back to where it began.
    closed: bool,
    /// Its first end and its last are carried past the skeleton: they are straight.
    carried: (bool, bool),
    /// How much of the pen's half-width each place along it is drawn with, on its left
    /// and on its right: less on the outer side near an end that thins into a join.
    swell: Vec<(f64, f64)>,
}

/// `text` as the paths a pen follows: its left edge at `x`, its baseline at `baseline`,
/// in a picture's coordinates, where down is more.
fn paths(text: &str, x: f64, baseline: f64, size: f64, style: Style) -> Vec<Path> {
    let unit = size / EM;
    let tight = style.weight.pen() / 2.0 * TIGHT;
    // How far out from its middle a stem's edge is.
    let stem = style.weight.pen() / 2.0;
    let mut out = Vec::new();
    let mut pen = 0.0;
    for ch in text.chars() {
        let (g, mark) = find(ch, style.cut);
        let (narrow, inset, advance) = fit(g, style, mark.is_some());
        let place = |p: (f64, f64), dx: f64, dy: f64| (x + (pen + inset + dx + p.0 * narrow) * unit, baseline - (p.1 + dy) * unit);
        // A stroke's ends, by the skeleton's own measure: a single run is a stem or a bar,
        // and an end after a long enough straight is an arm.
        let path = |s: &Stroke, dx: f64, dy: f64| {
            // The path, with no place said twice: a corner that used up all of a side
            // leaves the side's end and the curve's start in one place.
            let mut round: Vec<(f64, f64)> = Vec::new();
            for p in rounded(s, tight) {
                if round.last().is_none_or(|q: &(f64, f64)| (q.0 - p.0).abs() > 1e-9 || (q.1 - p.1).abs() > 1e-9) {
                    round.push(p);
                }
            }
            let far = |a: (f64, f64), b: (f64, f64)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
            let n = round.len();
            let straight = |a: usize, b: usize| n == 2 || far(round[a], round[b]) >= STRAIGHT;
            // An end that joins another stroke stops on that one's middle, and is not carried.
            let carried = if n < 2 { (false, false) } else { (!s.joins.0 && straight(0, 1), !s.joins.1 && straight(n - 2, n - 1)) };
            // How far across each place is from the stroke's first place and from its last:
            // the swell is by how far out it is from the stem an end thins into.
            // Only in the half of the stroke that end is in: a bowl that leaves a stem and
            // comes back to it is as near the stem at its far end as at its near one.
            let mut along = vec![0.0; n];
            for i in 1..n {
                along[i] = along[i - 1] + far(round[i - 1], round[i]);
            }
            let half = along.last().copied().unwrap_or(0.0) / 2.0;
            let across: Vec<(f64, f64)> = round
                .iter()
                .zip(&along)
                .map(|(p, d)| (if *d <= half { (p.0 - round[0].0).abs() } else { f64::MAX }, if *d >= half { (p.0 - round[n - 1].0).abs() } else { f64::MAX }))
                .collect();
            let grown = |d: f64| {
                // A quarter of a round: straight up out of the stem and over to level, so
                // that the outside of a bowl is a fuller curve than its counter, and what
                // is left at the stem is a notch. (Eased in, it was a bevel.)
                let t = ((d - stem) / SWELL).clamp(0.0, 1.0);
                THIN + (1.0 - THIN) * (1.0 - (1.0 - t) * (1.0 - t)).sqrt()
            };
            let pts: Vec<(f64, f64)> = round.into_iter().map(|p| place(p, dx, dy)).collect();
            // The outer side of the stroke near an end: the side away from the way it
            // first turns from there (or last turns, coming to its end). Found in the
            // picture, where the outline is made, so that left there is left here.
            let outer = |from_end: bool| -> f64 {
                let turn = |i: usize| {
                    let (a, b, c) = (pts[i - 1], pts[i], pts[i + 1]);
                    (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0)
                };
                let mut at = (1..n.saturating_sub(1)).map(turn);
                let first = if from_end { at.rev().find(|c| c.abs() > 1e-9) } else { at.find(|c| c.abs() > 1e-9) };
                -first.unwrap_or(0.0).signum()
            };
            let (near, far_end) = (if s.thins.0 { outer(false) } else { 0.0 }, if s.thins.1 { outer(true) } else { 0.0 });
            let swell = across
                .iter()
                .map(|(from_first, from_last)| {
                    let on = |side: f64| (if near == side { grown(*from_first) } else { 1.0 }).min(if far_end == side { grown(*from_last) } else { 1.0 });
                    (on(1.0), on(-1.0))
                })
                .collect();
            Path { pts, closed: s.closed, carried, swell }
        };
        for s in &g.strokes {
            out.push(path(s, 0.0, 0.0));
        }
        if let Some((m, lift)) = mark {
            // Over the middle of the letter it marks.
            for s in &m.strokes {
                out.push(path(s, g.width * narrow / 2.0, lift));
            }
        }
        pen += advance;
    }
    out
}

/// `text` as the paths a pen follows.
#[cfg(test)]
pub fn strokes(text: &str, x: f64, baseline: f64, size: f64, style: Style) -> Vec<Vec<(f64, f64)>> {
    paths(text, x, baseline, size, style).into_iter().map(|p| p.pts).collect()
}

/// A path as the outline of the stroke a flat pen of half-width `h` leaves along it: one
/// polygon, to be filled.
///
/// The two sides are the path moved to its left and to its right by the pen's half-width
/// there: `h`, less [`CONTRAST`] of it as the path goes across, times the path's `swell`
/// at that place on that side (nothing said is the whole of it). Round a curve the sides follow it.
/// At a corner the outer side's two edges are carried on until they meet — a mitre —
/// unless they would meet further off than [`MITRE`], and then the point is cut square
/// across; the inner side's meet where they cross, and at a sharp join of two upright
/// strokes a slit is cut on from there ([`SLIT`]). An open path's ends are cut square —
/// or, where `carried` says so, carried on to the ruled line the letters stand between,
/// so that a stem stands as tall as a bowl beside it and a stroke that ends on another's
/// middle reaches that one's far edge. A closed path is its outer side and its inner,
/// joined by a cut the fill does not see. A path of one place is a dot: a rounded square.
///
/// The polygon may cross itself where the skeleton does (the bar of a 4); it is filled by
/// winding, which every writer here does, so a crossing is ink and not a hole.
fn outline(path: &[(f64, f64)], closed: bool, h: f64, carried: (bool, bool), swell: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut pts: Vec<(f64, f64)> = Vec::with_capacity(path.len());
    let mut sided: Vec<(f64, f64)> = Vec::with_capacity(path.len());
    for (i, p) in path.iter().enumerate() {
        if pts.last().is_none_or(|q: &(f64, f64)| (q.0 - p.0).abs() > 1e-9 || (q.1 - p.1).abs() > 1e-9) {
            pts.push(*p);
            sided.push(swell.get(i).copied().unwrap_or((1.0, 1.0)));
        }
    }
    if closed && pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
        sided.pop();
    }
    let Some(first) = pts.first().copied() else { return Vec::new() };
    if pts.len() == 1 {
        // A square with its corners rounded right off: a box, as every bowl here is, and
        // not a ball.
        let r = h * DOT;
        let bend = |v: f64| v.signum() * v.abs().sqrt();
        return (0..ROUND).map(|k| k as f64 * std::f64::consts::TAU / ROUND as f64).map(|a| (first.0 + r * bend(a.cos()), first.1 + r * bend(a.sin()))).collect();
    }
    let n = pts.len();
    let sub = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0, a.1 - b.1);
    let len = |v: (f64, f64)| (v.0 * v.0 + v.1 * v.1).sqrt();
    // The way the path goes along each of its sides, and how long each is.
    let sides = if closed { n } else { n - 1 };
    let run: Vec<((f64, f64), f64)> = (0..sides)
        .map(|i| {
            let v = sub(pts[(i + 1) % n], pts[i]);
            let l = len(v).max(1e-12);
            ((v.0 / l, v.1 / l), l)
        })
        .collect();
    let normal = |d: (f64, f64)| (-d.1, d.0);
    // The pen's half-width going a way: all of it up and down, less across.
    let going = |d: (f64, f64)| h * (1.0 - CONTRAST * d.0 * d.0);
    let side = |sign: f64| -> Vec<(f64, f64)> {
        // How much of the pen's half-width this side has at each place.
        let much: Vec<f64> = sided.iter().map(|m| if sign > 0.0 { m.0 } else { m.1 }).collect();
        // How far past the skeleton a ruled line is: half a bar's thickness.
        let level = |i: usize| h * (1.0 - CONTRAST) * much[i];
        let mut out = Vec::with_capacity(n + 4);
        for i in 0..n {
            let p = pts[i];
            if !closed && (i == 0 || i == n - 1) {
                // An end. Not carried, it is cut square where the skeleton stops. Carried, it
                // goes on to the ruled line: as far past the skeleton as a stroke lying
                // along that line is thick — so a stem ends level with a bar, and a bar
                // flush with a stem — and a slanting stroke is cut along the line itself.
                let d = if i == 0 { run[0].0 } else { run[sides - 1].0 };
                let (nx, ny) = normal(d);
                let w = going(d) * much[i];
                let away = if i == 0 { (-d.0, -d.1) } else { d };
                if !(if i == 0 { carried.0 } else { carried.1 }) {
                    out.push((p.0 + sign * nx * w, p.1 + sign * ny * w));
                } else if d.1.abs() >= STEEP && d.0.abs() > 0.1 {
                    let level = away.1.signum() * level(i);
                    let t = (level - sign * ny * w) / away.1;
                    out.push((p.0 + sign * nx * w + away.0 * t, p.1 + level));
                } else {
                    let past = h * (1.0 - CONTRAST * d.1 * d.1) * much[i];
                    out.push((p.0 + away.0 * past + sign * nx * w, p.1 + away.1 * past + sign * ny * w));
                }
                continue;
            }
            let ((d1, l1), (d2, l2)) = (run[(i + sides - 1) % sides], run[i % sides]);
            let (n1, n2) = (normal(d1), normal(d2));
            let (n1, n2) = ((sign * n1.0, sign * n1.1), (sign * n2.0, sign * n2.1));
            let (cross, dot) = (d1.0 * d2.1 - d1.1 * d2.0, d1.0 * d2.0 + d1.1 * d2.1);
            // The pen's half-width coming in and going out: they differ at a corner
            // between an upright and a bar.
            let (h1, h2) = (going(d1) * much[i], going(d2) * much[i]);
            let m = (n1.0 + n2.0, n1.1 + n2.1);
            let ml = len(m);
            // Straight on — or doubled back, which no skeleton does: the side goes by.
            if cross.abs() < 1e-9 || ml < 1e-9 {
                out.push((p.0 + n1.0 * h1, p.1 + n1.1 * h1));
                continue;
            }
            let m = (m.0 / ml, m.1 / ml);
            let cos_half = m.0 * n1.0 + m.1 * n1.1;
            if dot > CORNER {
                // The way round a curve: the side follows, at the width the pen has here.
                let w = (h1 + h2) / 2.0 / cos_half;
                out.push((p.0 + m.0 * w, p.1 + m.1 * w));
                continue;
            }
            // A corner: where the edge coming in, carried on, meets the edge going out.
            let a = (h2 - h1 * (n1.0 * n2.0 + n1.1 * n2.1)) / (d1.0 * n2.0 + d1.1 * n2.1);
            let meet = (p.0 + n1.0 * h1 + d1.0 * a, p.1 + n1.1 * h1 + d1.1 * a);
            let hw = h1.max(h2);
            if cross * sign < 0.0 {
                // The outside of the turn. A point that goes up and comes down again — an
                // apex, or a W's foot — and would stand past the ruled line is cut along it.
                let up = m.1.signum();
                if d1.1 * d2.1 < 0.0 && d1.1.abs() > 0.2 && d2.1.abs() > 0.2 && (meet.1 - p.1) * up > level(i) {
                    let (a, b) = ((up * level(i) - n1.1 * h1) / d1.1, (up * level(i) - n2.1 * h2) / d2.1);
                    out.push((p.0 + n1.0 * h1 + d1.0 * a, p.1 + up * level(i)));
                    out.push((p.0 + n2.0 * h2 + d2.0 * b, p.1 + up * level(i)));
                } else if len(sub(meet, p)) > MITRE * hw {
                    let (a, b) = (hw * (MITRE - cos_half) / (d1.0 * m.0 + d1.1 * m.1), hw * (MITRE - cos_half) / (d2.0 * m.0 + d2.1 * m.1));
                    out.push((p.0 + n1.0 * h1 + d1.0 * a, p.1 + n1.1 * h1 + d1.1 * a));
                    out.push((p.0 + n2.0 * h2 + d2.0 * b, p.1 + n2.1 * h2 + d2.1 * b));
                } else {
                    out.push(meet);
                }
            } else {
                // The inside: where the two edges cross — unless a side is too short to
                // get there, and then the corner itself, which is inside the ink.
                let reach = hw * ((1.0 - dot) / (1.0 + dot).max(1e-9)).sqrt();
                if reach > l1.min(l2) {
                    out.push(p);
                } else if dot < 0.05 && d1.1.abs() > 0.5 && d2.1.abs() > 0.5 {
                    // A sharp join of two strokes that stand up: a slit, from the inside
                    // corner in toward the skeleton's.
                    let deep = len(sub(meet, p)) * SLIT.0 + hw * SLIT.1;
                    let gap = hw * SLIT_MOUTH;
                    out.push((meet.0 - d1.0 * gap, meet.1 - d1.1 * gap));
                    out.push((meet.0 - m.0 * deep, meet.1 - m.1 * deep));
                    out.push((meet.0 + d2.0 * gap, meet.1 + d2.1 * gap));
                } else {
                    out.push(meet);
                }
            }
        }
        out
    };
    let (left, right) = (side(1.0), side(-1.0));
    let mut out = left.clone();
    if closed {
        // Round the outside, across to the inside, back round it the other way, and across again.
        out.push(left[0]);
        out.push(right[0]);
        out.extend(right.iter().skip(1).rev());
        out.push(right[0]);
    } else {
        out.extend(right.iter().rev());
    }
    out
}

/// `text` as a picture's items: one filled outline a stroke.
#[cfg(test)]
pub fn items(text: &str, x: f64, baseline: f64, size: f64, style: Style, color: [u8; 3]) -> Vec<Item> {
    let h = pen(size, style.weight) / 2.0;
    paths(text, x, baseline, size, style).into_iter().map(|p| Item::Polygon { pts: outline(&p.pts, p.closed, h, p.carried, &p.swell), fill: color, stroke: None }).collect()
}

/// Where a row of type's baseline is, for text an `Item::Text` puts at `y`: the writers
/// set a row a quarter taller than its type and the type low in it.
fn baseline_of(y: f64, size: f64) -> f64 {
    y + size * 0.9
}

/// The names the cuts go by where a text says which it is set in — a picture's text
/// names its font, and these are fonts. No name is the sans.
pub const CONDENSED: &str = "Shapes Condensed";
pub const MONO: &str = "Shapes Mono";

/// How a text is lettered, by the font it names: the sans for none, a cut for its name,
/// the bold pen for bold. `None` for any other name — a family somebody chose for a
/// shape — which is the machine's to set, as it was.
pub fn style_for(font: Option<&str>, bold: bool) -> Option<Style> {
    let cut = match font {
        None => Cut::Sans,
        Some(CONDENSED) => Cut::Condensed,
        Some(MONO) => Cut::Mono,
        Some(_) => return None,
    };
    Some(Style::new(cut, if bold { Weight::Bold } else { Weight::Regular }))
}

/// A text as the outlines to fill, for one a picture puts at `(x, y)` — the top-left of
/// its row.
pub fn outlines(text: &str, x: f64, y: f64, size: f64, style: Style) -> Vec<Vec<(f64, f64)>> {
    let h = pen(size, style.weight) / 2.0;
    paths(text, x, baseline_of(y, size), size, style).into_iter().map(|p| outline(&p.pts, p.closed, h, p.carried, &p.swell)).collect()
}

/// Where that text's baseline is: what a writer that sets the same words unseen, to be
/// found and selected, sets them on.
pub fn baseline(y: f64, size: f64) -> f64 {
    baseline_of(y, size)
}

/// A draft's mark as the outlines to fill: `text` in the bold sans, its middle at
/// `centre`, leant `angle` degrees anticlockwise.
pub fn mark(text: &str, centre: (f64, f64), size: f64, angle: f64) -> Vec<Vec<(f64, f64)>> {
    let style = Style::new(Cut::Sans, Weight::Bold);
    // Set level about the origin — half its width either side, half a capital's height
    // above and below — then turned and moved to its place.
    let (sin, cos) = (-angle).to_radians().sin_cos();
    let turn = |p: (f64, f64)| (centre.0 + p.0 * cos - p.1 * sin, centre.1 + p.0 * sin + p.1 * cos);
    let h = pen(size, style.weight) / 2.0;
    paths(text, -width(text, size, style) / 2.0, size * 0.35, size, style).into_iter().map(|p| outline(&p.pts, p.closed, h, p.carried, &p.swell).into_iter().map(turn).collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SANS: Style = Style::new(Cut::Sans, Weight::Regular);
    use super::SANS as SET;

    #[test]
    fn two_stems_side_by_side_stand_apart_and_a_line_sets_no_wider_than_its_cells() {
        // The ink of an l and the l after it: what the pen moves on by, less the
        // skeleton and the pen's own width. A gap narrower than a stem closes first
        // when a sheet is looked at small: the running text's is a stem at least, and
        // the bold's and the small type's are what the running text's once was.
        for (cut, weight, least) in [(Cut::Sans, Weight::Regular, Weight::Regular.pen()), (Cut::Sans, Weight::Bold, 0.65), (Cut::Condensed, Weight::Regular, 0.65)] {
            let (g, _) = find('l', cut);
            let (narrow, _, advance) = fit(g, Style::new(cut, weight), false);
            let gap = advance - g.width * narrow - weight.pen();
            assert!(gap >= least - 1e-9, "{cut:?} {weight:?}: {gap:.2} between two stems");
        }
        // And the room was not added to the line: running text advances by what it did
        // when the labels' cells were laid out for it — 4.62 units a letter in the sans
        // and 3.85 in the condensed.
        let text = "NO AUTHENTICATION: no hop on this path checks identity. Anyone who can reach Nginx can read /api/state, and customer-api calls the source over plain HTTP with no credentials.";
        for (cut, most) in [(Cut::Sans, 4.62), (Cut::Condensed, 3.85)] {
            let mean = width(text, EM, Style::new(cut, Weight::Regular)) / text.chars().count() as f64;
            assert!(mean <= most, "{cut:?}: {mean:.3} units a letter");
        }
    }

    #[test]
    fn every_character_a_keyboard_types_has_a_skeleton() {
        let table = glyphs();
        let missing: String = (' '..='~').filter(|c| !table.contains_key(&name_of(*c))).collect();
        assert!(missing.is_empty(), "no skeleton for {missing:?}");
        // And what the app itself writes: its dots, dashes, arrows, and the key mark.
        for c in "·—–…→←↑↓×⚿".chars() {
            assert!(table.contains_key(&name_of(c)), "no skeleton for {c:?}");
        }
    }

    #[test]
    fn every_accented_letter_of_latin_1_is_its_letter_and_a_mark() {
        for c in "àáâãäåçèéêëìíîïñòóôõöùúûüýÿÀÁÂÃÄÅÇÈÉÊËÌÍÎÏÑÒÓÔÕÖÙÚÛÜÝ".chars() {
            let (g, mark) = find(c, Cut::Sans);
            assert!(mark.is_some() && *g != glyphs()["notdef"], "{c} is not composed");
        }
        // A capital's mark stands over the capital, and an i's takes the place of its dot.
        let top = |c: char| strokes(&c.to_string(), 0.0, 0.0, 10.0, SANS).iter().flatten().map(|p| p.1).fold(f64::MAX, f64::min);
        assert!(top('É') < top('é') - 1.5, "{} against {}", top('É'), top('é'));
        assert_eq!(strokes("í", 0.0, 0.0, 10.0, SANS).len(), 2, "a stem and an acute, and no dot");
    }

    #[test]
    fn every_skeleton_stays_inside_the_width_it_says_and_between_the_descender_and_the_marks() {
        for (name, g) in glyphs() {
            let mark = COMPOSED.iter().any(|(_, _, m)| m == name);
            for (x, y) in g.strokes.iter().flat_map(|s| rounded(s, 0.0)) {
                assert!(mark || (-0.01..=g.width + 0.01).contains(&x), "{name}: {x} is outside its width of {}", g.width);
                assert!((-2.01..=8.0).contains(&y), "{name}: {y} is off the line");
            }
            assert!(name == "space" || !g.strokes.is_empty(), "{name} has nothing to draw");
        }
    }

    #[test]
    fn a_rounded_corner_touches_both_its_sides_and_a_short_side_is_shared() {
        // A right angle, rounded by 1: it leaves one side a unit before the corner and
        // joins the other a unit after, and never reaches the corner itself.
        let path = rounded(&Stroke { pts: vec![(0.0, 0.0, 0.0), (0.0, 5.0, 1.0), (5.0, 5.0, 0.0)], closed: false, joins: (false, false), thins: (false, false) }, 0.0);
        assert_eq!(path.first(), Some(&(0.0, 0.0)));
        assert!(path.iter().any(|p| (p.0 - 0.0).abs() < 1e-9 && (p.1 - 4.0).abs() < 1e-9), "leaves the side at 4: {path:?}");
        assert!(path.iter().any(|p| (p.0 - 1.0).abs() < 1e-9 && (p.1 - 5.0).abs() < 1e-9), "joins the next at 1");
        assert!(!path.contains(&(0.0, 5.0)), "the corner itself is cut off");
        // Two corners on a side two long, each wanting 1.6 of it: a unit each, and no more.
        let tight = rounded(&Stroke { pts: vec![(0.0, 0.0, 0.0), (0.0, 5.0, 1.6), (2.0, 5.0, 1.6), (2.0, 0.0, 0.0)], closed: false, joins: (false, false), thins: (false, false) }, 0.0);
        assert!(tight.iter().any(|p| (p.0 - 1.0).abs() < 1e-9 && (p.1 - 5.0).abs() < 1e-9), "they meet in the middle: {tight:?}");
        assert!(tight.iter().all(|p| p.1 <= 5.0 + 1e-9 && p.0 >= -1e-9 && p.0 <= 2.0 + 1e-9), "and neither overshoots");
        // A closed stroke comes back to where it began.
        let o = rounded(&glyphs()["o"].strokes[0], 0.0);
        assert_eq!(o.first(), o.last());
        // A corner tighter than it is told the pen is wide is left as it is written.
        let sharp = rounded(&Stroke { pts: vec![(0.0, 0.0, 0.0), (0.0, 5.0, 0.5), (5.0, 5.0, 0.0)], closed: false, joins: (false, false), thins: (false, false) }, 0.6);
        assert_eq!(sharp, [(0.0, 0.0), (0.0, 5.0), (5.0, 5.0)]);
    }

    #[test]
    fn the_cuts_are_one_set_of_skeletons_set_three_ways() {
        let word = "Landing zone";
        let mono = Style::new(Cut::Mono, Weight::Regular);
        assert!(width(word, 20.0, Style::new(Cut::Condensed, Weight::Regular)) < width(word, 20.0, SANS) * 0.9);
        // Mono: every character the same advance, the widest letters set narrower to fit.
        assert_eq!(width("iii", 10.0, mono), width("WWW", 10.0, mono));
        assert_eq!(width("abcd", 10.0, mono), 4.0 * MONO_ADVANCE);
        let w = strokes("W", 0.0, 0.0, 10.0, mono);
        let (lo, hi) = w.iter().flatten().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.0), hi.max(p.0)));
        assert!(lo >= 0.0 && hi <= MONO_ADVANCE, "W stays in its cell: {lo}..{hi}");
        // A heavier pen is the same skeleton, a little further apart.
        assert_eq!(strokes(word, 0.0, 0.0, 20.0, SANS).len(), strokes(word, 0.0, 0.0, 20.0, Style::new(Cut::Sans, Weight::Bold)).len());
        assert!(pen(20.0, Weight::Bold) > pen(20.0, Weight::Regular) && width(word, 20.0, Style::new(Cut::Sans, Weight::Bold)) > width(word, 20.0, SANS));
        // And the mono cut has its own i and l: a serif, so they are not two stems.
        assert!(strokes("i", 0.0, 0.0, 10.0, mono).len() > strokes("i", 0.0, 0.0, 10.0, SANS).len());
        assert!(strokes("l", 0.0, 0.0, 10.0, mono).iter().map(Vec::len).sum::<usize>() > strokes("l", 0.0, 0.0, 10.0, SANS).iter().map(Vec::len).sum::<usize>());
    }

    #[test]
    fn type_scales_with_its_size_and_sits_on_its_baseline() {
        let h = strokes("H", 100.0, 50.0, 20.0, SANS);
        let (top, bottom) = h.iter().flatten().fold((f64::MAX, f64::MIN), |(t, b), p| (t.min(p.1), b.max(p.1)));
        assert_eq!((top, bottom), (50.0 - 14.0, 50.0), "a capital is seven tenths of the size, standing on the baseline");
        assert!(h.iter().flatten().all(|p| p.0 >= 100.0));
        assert_eq!(width("H", 40.0, SANS), 2.0 * width("H", 20.0, SANS));
        // A character there is no skeleton for is the empty box, as wide as one.
        assert_eq!(width("\u{4e2d}", 10.0, SANS), glyphs()["notdef"].width * SET);
    }

    #[test]
    fn a_text_is_lettered_by_the_font_it_names_and_another_family_is_the_machine_s() {
        assert_eq!(style_for(None, false), Some(SANS));
        assert_eq!(style_for(None, true), Some(Style::new(Cut::Sans, Weight::Bold)));
        assert_eq!(style_for(Some(CONDENSED), false), Some(Style::new(Cut::Condensed, Weight::Regular)));
        assert_eq!(style_for(Some(MONO), false), Some(Style::new(Cut::Mono, Weight::Regular)));
        assert_eq!(style_for(Some("Menlo"), false), None);
        // The outlines of a text put at a row's top stand on that row's baseline.
        let ink = outlines("H", 10.0, 100.0, 20.0, SANS);
        let (_, top, _, bottom) = bounds(&ink.concat());
        let line = pen(20.0, Weight::Regular) / 2.0 * (1.0 - CONTRAST);
        assert!((bottom - (baseline(100.0, 20.0) + line)).abs() < 1e-9 && (top - (baseline(100.0, 20.0) - 14.0 - line)).abs() < 1e-9);
    }

    #[test]
    fn a_draft_s_mark_is_lettered_about_its_middle_and_leans() {
        let level = mark("DRAFT", (500.0, 300.0), 100.0, 0.0);
        let (x0, y0, x1, y1) = bounds(&level.concat());
        assert!(((x0 + x1) / 2.0 - 500.0).abs() < 1.0 && ((y0 + y1) / 2.0 - 300.0).abs() < 1.0, "about its middle: {x0}..{x1}, {y0}..{y1}");
        // Leant anticlockwise, its right end is higher than its left.
        let leant = mark("DRAFT", (500.0, 300.0), 100.0, 22.0);
        let all = leant.concat();
        let left = all.iter().filter(|p| p.0 < 400.0).map(|p| p.1).sum::<f64>() / all.iter().filter(|p| p.0 < 400.0).count() as f64;
        let right = all.iter().filter(|p| p.0 > 600.0).map(|p| p.1).sum::<f64>() / all.iter().filter(|p| p.0 > 600.0).count() as f64;
        assert!(right < left - 30.0, "{right} against {left}");
        assert_eq!(leant.len(), level.len());
    }

    fn bounds(poly: &[(f64, f64)]) -> (f64, f64, f64, f64) {
        poly.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |(x0, y0, x1, y1), p| (x0.min(p.0), y0.min(p.1), x1.max(p.0), y1.max(p.1)))
    }

    #[test]
    fn a_stroke_s_outline_ends_square_and_turns_a_square_corner_to_a_point() {
        let bar = 1.0 - CONTRAST;
        // A stem: a rectangle, the pen's width across, and past each end by half a bar's
        // thickness — where a bar lying along the line would end.
        let stem = outline(&[(10.0, 0.0), (10.0, 20.0)], false, 2.0, (true, true), &[]);
        assert_eq!(bounds(&stem), (8.0, -2.0 * bar, 12.0, 20.0 + 2.0 * bar));
        assert_eq!(stem.len(), 4, "four corners and nothing round: {stem:?}");
        // The end of a curve is cut where the skeleton stops.
        assert_eq!(bounds(&outline(&[(10.0, 0.0), (10.0, 20.0)], false, 2.0, (false, true), &[])), (8.0, 0.0, 12.0, 20.0 + 2.0 * bar));
        // An L: its outside corner is one point, where its two outer edges meet — the
        // upright's at the pen's whole width, the bar's at what it is going across.
        let l = outline(&[(0.0, 0.0), (0.0, 10.0), (10.0, 10.0)], false, 1.0, (true, true), &[]);
        assert_eq!(l.len(), 6);
        assert!(l.iter().any(|p| (p.0 + 1.0).abs() < 1e-9 && (p.1 - (10.0 + bar)).abs() < 1e-9), "the outside corner: {l:?}");
        assert!(l.iter().any(|p| (p.0 - 1.0).abs() < 1e-9 && (p.1 - (10.0 - bar)).abs() < 1e-9), "and the inside one");
        // The bar is thinner than the upright all the way along, and ends a stem's half-width on.
        assert!(l.iter().any(|p| (p.0 - 11.0).abs() < 1e-9 && (p.1 - (10.0 - bar)).abs() < 1e-9), "{l:?}");
        // A dot is a square with its corners rounded off: as wide as a ball, and fuller.
        let dot = outline(&[(5.0, 5.0), (5.0, 5.0)], false, 1.0, (false, false), &[]);
        assert_eq!(dot.len(), ROUND);
        let (x0, y0, x1, y1) = bounds(&dot);
        assert!((x0 - (5.0 - DOT)).abs() < 1e-9 && (x1 - (5.0 + DOT)).abs() < 1e-9 && (y0 - (5.0 - DOT)).abs() < 1e-9 && (y1 - (5.0 + DOT)).abs() < 1e-9);
        let far = dot.iter().map(|p| ((p.0 - 5.0).powi(2) + (p.1 - 5.0).powi(2)).sqrt()).fold(0.0, f64::max);
        assert!(far > DOT * 1.1 && far < DOT * 1.3, "its corners stand out past a circle's, and are not a square's: {far}");
    }

    #[test]
    fn a_letter_s_feet_and_its_apex_are_cut_along_the_lines_it_stands_between() {
        // An A's legs: its apex at the top line, its feet on the bottom one.
        let h = 4.0;
        let bar = h * (1.0 - CONTRAST);
        let a = outline(&[(0.0, 70.0), (26.0, 0.0), (52.0, 70.0)], false, h, (true, true), &[]);
        let (x0, top, x1, bottom) = bounds(&a);
        assert!((top + bar).abs() < 1e-9 && (bottom - (70.0 + bar)).abs() < 1e-9, "between {top} and {bottom}");
        // Flat: two corners on the top line, square to the letter, and four on the bottom.
        let on = |y: f64| a.iter().filter(|p| (p.1 - y).abs() < 1e-9).collect::<Vec<_>>();
        assert_eq!(on(top).len(), 2, "{a:?}");
        assert!((on(top)[0].0 + on(top)[1].0 - 52.0).abs() < 1e-9);
        assert_eq!(on(bottom).len(), 4, "each foot is cut level: {a:?}");
        assert!(x0 < 0.0 && x1 > 52.0, "and a foot is as wide as the slant makes it");
        // A W's feet, in the letter itself: nothing of it is under the line a stem ends on.
        let foot = |text: &str| -> f64 {
            let h = pen(100.0, Weight::Bold) / 2.0;
            paths(text, 0.0, 0.0, 100.0, Style::new(Cut::Sans, Weight::Bold)).iter().flat_map(|p| outline(&p.pts, p.closed, h, p.carried, &p.swell)).map(|q| q.1).fold(f64::MIN, f64::max)
        };
        assert!((foot("W") - foot("I")).abs() < 1e-6 && (foot("A") - foot("I")).abs() < 1e-6 && (foot("v") - foot("I")).abs() < 1e-6);
        // Inside the apex a slit runs on up from the counter's corner, toward the point.
        let inside = 4.0 / (26.0f64 / (26.0f64 * 26.0 + 70.0 * 70.0).sqrt());
        let slit = a.iter().filter(|p| (p.0 - 26.0).abs() < 1e-6 && p.1 > 0.0).map(|p| p.1).fold(f64::MAX, f64::min);
        assert!(slit < inside - 4.0 && slit > 0.0, "the slit's tip at {slit}, the counter's corner at {inside}");
        // The corner a bar makes with a diagonal has none: its inside is one corner, not three.
        assert!(outline(&[(0.0, 0.0), (40.0, 0.0), (0.0, 50.0)], false, 2.0, (true, true), &[]).len() <= 7);
        assert_eq!(a.len(), 9, "where the apex's inside is three: two to a foot, two across the top");
        // A slope too shallow to cut that way is cut square across itself.
        let arm = outline(&[(0.0, 0.0), (20.0, 8.0)], false, 2.0, (true, true), &[]);
        assert_eq!(arm.len(), 4);
        assert!(bounds(&arm).2 < 24.0, "{arm:?}");
    }

    #[test]
    fn a_closed_stroke_is_a_ring_and_no_letter_s_outline_strays_far_from_its_skeleton() {
        // An o: its outline goes round the outside and round the inside.
        let h = pen(100.0, Weight::Regular) / 2.0;
        let path = &paths("o", 0.0, 0.0, 100.0, SANS)[0];
        assert!(path.closed);
        let ring = outline(&path.pts, true, h, path.carried, &path.swell);
        let (sx0, sy0, sx1, sy1) = bounds(&path.pts);
        let (x0, y0, x1, y1) = bounds(&ring);
        // Its sides the pen's whole width; its top and bottom, where the pen goes across, less.
        let across = h * (1.0 - CONTRAST);
        assert!((x0 - (sx0 - h)).abs() < 0.01 && (x1 - (sx1 + h)).abs() < 0.01 && (y0 - (sy0 - across)).abs() < 0.01 && (y1 - (sy1 + across)).abs() < 0.01);
        let inside = ring.iter().filter(|p| p.0 > sx0 + h * 0.9 && p.0 < sx1 - h * 0.9 && p.1 > sy0 + h * 0.9 && p.1 < sy1 - h * 0.9).count();
        assert!(inside > 8, "and has an inside edge: {inside}");
        // Every glyph, every weight: no corner of an outline further from its skeleton than a blunt mitre.
        for weight in [Weight::Light, Weight::Regular, Weight::Medium, Weight::Bold] {
            let style = Style::new(Cut::Sans, weight);
            let h = pen(100.0, weight) / 2.0;
            for name in glyphs().keys().filter(|n| n.chars().count() == 1) {
                for path in paths(name, 0.0, 0.0, 100.0, style) {
                    let (sx0, sy0, sx1, sy1) = bounds(&path.pts);
                    let reach = h * 3.2 + 0.01;
                    for q in outline(&path.pts, path.closed, h, path.carried, &path.swell) {
                        assert!(q.0 >= sx0 - reach && q.0 <= sx1 + reach && q.1 >= sy0 - reach && q.1 <= sy1 + reach, "{name} at {weight:?}: {q:?} is far from its stroke");
                    }
                }
            }
        }
    }

    #[test]
    fn a_stem_is_carried_to_the_line_and_the_end_of_a_curve_is_not() {
        let ends = |c: &str| -> Vec<(bool, bool)> { paths(c, 0.0, 0.0, 100.0, Style::new(Cut::Sans, Weight::Bold)).iter().map(|p| p.carried).collect() };
        assert_eq!(ends("I"), [(true, true); 3], "a stem, and a bar across its head and its foot");
        assert_eq!(ends("n"), [(true, true), (false, true)], "the arch springs from inside its stem and lands on the line");
        // The bar of an e starts on its side; its terminal is the end of a curve.
        assert_eq!(ends("e"), [(true, false)]);
        assert_eq!(ends("c"), [(false, false)]);
        // So a bold e keeps its opening: nothing is drawn in the gap under its bar, at its right.
        let h = pen(100.0, Weight::Bold) / 2.0;
        let e = &paths("e", 0.0, 0.0, 100.0, Style::new(Cut::Sans, Weight::Bold))[0];
        let ink = outline(&e.pts, e.closed, h, e.carried, &e.swell);
        let right = e.pts.iter().map(|p| p.0).fold(f64::MIN, f64::max);
        let bar = -25.0 + h;
        let terminal = ink.iter().filter(|p| p.0 > right - h && p.1 > bar + 0.5).map(|p| p.1).fold(f64::MAX, f64::min);
        assert!(terminal - bar > 3.0, "and it is open: the bar's under-edge at {bar}, the terminal's top at {terminal}");
    }

    #[test]
    fn a_stroke_thins_into_a_join_on_its_outer_side_and_its_inner_side_is_whole() {
        // An n's arch springs from its stem: one side thin there and whole by its foot,
        // the other whole all the way — the counter is the rounded box it always was.
        let n = &paths("n", 0.0, 0.0, 100.0, SANS)[1];
        let (thin, whole): (Vec<f64>, Vec<f64>) = n.swell.iter().copied().unzip();
        let (thin, whole) = if thin[0] < 1.0 { (thin, whole) } else { (whole, thin) };
        assert_eq!((thin.first(), thin.last()), (Some(&THIN), Some(&1.0)));
        assert!(thin.windows(2).all(|w| w[1] >= w[0]), "and never thinner again on the way");
        assert!(whole.iter().all(|m| *m == 1.0));
        // The thin side is the outside of the arch: above it. Its outline's top edge
        // starts below where it ends up; its under edge is the same height all along the top.
        let h = pen(100.0, Weight::Bold) / 2.0;
        let bold = &paths("n", 0.0, 0.0, 100.0, Style::new(Cut::Sans, Weight::Bold))[1];
        let ink = outline(&bold.pts, bold.closed, h, bold.carried, &bold.swell);
        let top = ink.iter().map(|p| p.1).fold(f64::MAX, f64::min);
        let stem_edge = bold.pts[0].0 + h;
        // Where the arch comes out of its stem, the highest ink is well under the arch's top: a notch.
        let at_stem = ink.iter().filter(|p| (p.0 - stem_edge).abs() < h * 0.5).map(|p| p.1).fold(f64::MAX, f64::min);
        assert!(at_stem > top + h * 0.4, "the notch: {at_stem} at the stem against {top} at the top");
        // A b's bowl leaves its stem and comes back: thin on the outside at both ends.
        let b = &paths("b", 0.0, 0.0, 100.0, SANS)[1];
        let outer = |m: &(f64, f64)| m.0.min(m.1);
        assert_eq!((b.swell.first().map(outer), b.swell.last().map(outer)), (Some(THIN), Some(THIN)));
        assert!(b.swell.iter().all(|m| m.0.max(m.1) == 1.0) && b.swell.iter().any(|m| outer(m) == 1.0));
        // An a thins where its bowl comes back to the stem, at the foot, and not at the top.
        let a = &paths("a", 0.0, 0.0, 100.0, SANS)[1];
        assert_eq!((a.swell.first().map(outer), a.swell.last().map(outer)), (Some(1.0), Some(THIN)));
        // A capital's bowl is the pen's whole width into its stem, and so is every stem and bar.
        assert!(paths("PRBDKHlo", 0.0, 0.0, 100.0, SANS).iter().all(|p| p.swell.iter().all(|m| *m == (1.0, 1.0))));
        // And a join is not carried past the stroke it lands on.
        assert_eq!(paths("b", 0.0, 0.0, 100.0, SANS)[1].carried, (false, false));
        assert_eq!(paths("R", 0.0, 0.0, 100.0, SANS)[2].carried, (false, true));
    }

    #[test]
    fn the_end_of_a_curve_is_cut_at_a_slant() {
        // A c's two terminals: neither is cut level or upright.
        let c = &paths("c", 0.0, 0.0, 100.0, SANS)[0];
        let h = pen(100.0, Weight::Regular) / 2.0;
        let ink = outline(&c.pts, c.closed, h, c.carried, &c.swell);
        for (a, b) in [(ink[0], ink[ink.len() - 1]), (ink[ink.len() / 2 - 1], ink[ink.len() / 2])] {
            let (dx, dy) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
            assert!(dx > h * 0.5 && dy > h * 0.5, "a terminal's cut from {a:?} to {b:?} is level or upright");
        }
    }

    #[test]
    fn a_g_is_two_bowls_a_link_between_them_and_an_ear() {
        let g = paths("g", 0.0, 0.0, 100.0, SANS);
        assert_eq!(g.iter().map(|p| p.closed).collect::<Vec<_>>(), [true, true, false, false]);
        let (_, top0, _, bottom0) = bounds(&g[0].pts);
        let (_, top1, _, bottom1) = bounds(&g[1].pts);
        assert!(top0 < bottom0 && bottom0 < top1 && top1 < 0.0 && bottom1 > 0.0, "one over the other, the lower one through the baseline");
        // The link reaches from the one to the other.
        let (_, lt, _, lb) = bounds(&g[2].pts);
        assert!((lt - bottom0).abs() < 1e-6 && (lb - top1).abs() < 1e-6);
    }

    /// `SHAPES_OUT=<dir> [SHAPES_EYEBALL=<file.json>] cargo test eyeball_the_lettering --
    /// --ignored`: the character set in every cut and weight, and — given a file — its
    /// showing layer on its sheet, lettered, on paper and as a blueprint.
    #[test]
    #[ignore]
    fn eyeball_the_lettering() {
        let Ok(out) = std::env::var("SHAPES_OUT") else { return };
        let ink = [0, 0, 0];
        let grey = [120, 120, 120];
        let mut items: Vec<Item> = Vec::new();
        let y = std::cell::Cell::new(150.0);
        let line = |items: &mut Vec<Item>, text: &str, size: f64, style: Style, color: [u8; 3], gap: f64| {
            items.extend(self::items(text, 100.0, y.get(), size, style, color));
            y.set(y.get() + size * 1.25 + gap);
        };
        let cuts = [("Shapes Sans", Cut::Sans), ("Shapes Condensed", Cut::Condensed), ("Shapes Mono", Cut::Mono)];
        line(&mut items, "Shapes lettering", 96.0, Style::new(Cut::Sans, Weight::Bold), ink, 10.0);
        line(&mut items, "One set of skeletons: the pen's width is the weight, a narrower setting the condensed cut, one advance the mono cut.", 30.0, SANS, grey, 50.0);
        for (name, cut) in cuts {
            line(&mut items, name, 34.0, Style::new(cut, Weight::Medium), [40, 40, 160], 14.0);
            for text in ["ABCDEFGHIJKLMNOPQRSTUVWXYZ", "abcdefghijklmnopqrstuvwxyz", "0123456789  . , : ; ! ? ' \" - – — _ ( ) [ ] { } / \\ | + = < > # % & * @ $ ^ ~", "· … × → ← ↑ ↓ ⚿   àáâãäå çèéêë ìíîï ñ òóôõö ùúûü ýÿ ø  ÀÉÎÕÜ Ç Ñ"] {
                line(&mut items, text, 56.0, Style::new(cut, Weight::Regular), ink, 0.0);
            }
            y.set(y.get() + 16.0);
            for (label, weight) in [("light", Weight::Light), ("regular", Weight::Regular), ("medium", Weight::Medium), ("bold", Weight::Bold)] {
                line(&mut items, &format!("{label}: ITS AWS Landing Zone — AppGate Zero Trust network, us-east-2 (Ohio)"), 46.0, Style::new(cut, weight), ink, 0.0);
            }
            y.set(y.get() + 16.0);
            for (text, size) in [("database · infra    task · business    VPC attachment    is embodied by    service insertion", 30.0), ("DATE RENDERED   WORKBENCH   PORTFOLIO   EVIDENCE 3 of 12   SHEET 1 of 2", 28.0), ("Il1 O0 rn m 5S 8B 2Z   ⚿ order_id  string   placed_at  timestamp   total  decimal   customer → Customer", 36.0), ("The quick brown fox jumps over the lazy dog, 1234567890 times.", 22.0)] {
                line(&mut items, text, size, Style::new(cut, Weight::Regular), ink, 4.0);
            }
            y.set(y.get() + 50.0);
        }
        let p = Picture { width: 3600, height: y.get() as u32 + 60, ground: Some([255, 255, 255]), items, mono: false };
        let path = std::path::Path::new(&out).join("6-shapes-lettering.png");
        crate::clean::raster(&p).save(&path).unwrap();
        println!("{}", path.display());

        // The letters whose strokes join or end on a curve, large: where the swoops, the
        // notches and the slanted cuts are.
        let mut big: Vec<Item> = Vec::new();
        for (row, (text, weight)) in [("a n h m u r b d", Weight::Bold), ("p q g e c s y k", Weight::Bold), ("A W M N K V Y v w", Weight::Bold), ("0 1 2 3 4 5 6 7 8 9", Weight::Bold), ("A W M N K v w k 4 5 6 9", Weight::Regular)].into_iter().enumerate() {
            big.extend(self::items(text, 80.0, 420.0 + row as f64 * 560.0, 480.0, Style::new(Cut::Sans, weight), ink));
        }
        let p = Picture { width: 3900, height: 2960, ground: Some([255, 255, 255]), items: big, mono: false };
        let path = std::path::Path::new(&out).join("9-shapes-joins.png");
        crate::clean::raster(&p).save(&path).unwrap();
        println!("{}", path.display());

        let Ok(file) = std::env::var("SHAPES_EYEBALL") else { return };
        let ws = crate::persistence::load(std::path::Path::new(&file)).unwrap();
        let t = &ws.tabs[ws.current];
        let doc = t.current();
        // As the app exports it: on its sheet, on paper and as a blueprint.
        for (name, appearance, draft) in [("7-shapes-in-use", crate::export::Appearance::Light, false), ("8-shapes-in-use-blueprint", crate::export::Appearance::Blue, true)] {
            let stamp = crate::blueprint::Stamp { layer: crate::blueprint::layers_on(doc), sheet: "1 of 1".into(), file: "its-aws-landing-zone.json".into(), workbench: "its-enterprise-architecture".into(), ..crate::blueprint::Stamp::of(&t.block, &t.name, draft) };
            let o = crate::export::Options { appearance, draft, block: Some(stamp), ..crate::export::Options::blueprint() };
            for ext in ["png", "svg", "pdf"] {
                let path = std::path::Path::new(&out).join(format!("{name}.{ext}"));
                let o = crate::export::Options { format: crate::export::Format::of_path(&path).unwrap(), ..o.clone() };
                println!("{}", crate::export::write(doc, &t.name, &o, &path).unwrap());
            }
        }
    }
}
