# Sliding on paper

In Preview, in print and in PDF, FileMaker closes the gaps that empty
fields leave. An object with « Sliding up » or « Sliding left »
(Inspector › Position › Sliding & visibility) moves into the space before
it, and a field takes only the space of its text. In Browse mode nothing
slides.

These rules were measured in Preview of FileMaker Pro 26.0.1 on macOS, on
twelve files with invented data: places and heights to the point, limits to
half a point or finer. They agree with everything that was measured. 🔸
marks what was not.

BaseCraft follows them: `print::slide` finds how big each object prints,
`fmstore::paginate::slide_left` and `slide_up` say how far it moves, and
`fmstore::paginate::paginate_slid` places the parts, now shorter.

## Sliding up

* An object that slides up keeps its distance to the lowest object above
  it. In the layout, the distance counts from where that object ends; on
  paper, from the lowest place where any of the objects above it now ends.
* With nothing above it, an object stays where it is.
* An object is above another one when it ends no more than 4 points below
  that one's upper edge (4 counts, 4.25 does not).
* With « Only objects directly above », the two must also share at least 4
  points of width (4 counts, 3.5 does not).
* An object that does not slide up stays, and holds what is below it. An
  empty field that slides only left does so too.
* All of this uses the places in the layout, before anything slides left.

An example: two fields 22 points high stand at 34 and 64, a text at 94.
With one line in each field (16 points on paper), the second field moves to
58 and the text to 82. With the first field empty, they move to 42 and 66.

## The part

* With « Also resize enclosing part », the part's lower edge keeps its
  distance to the lowest object in the same way. When several objects end
  at the same height, each of them needs both options.
* The body and the grand summaries get shorter, and 🔸 so do sub-summaries.
  Headers and footers keep their height, but the objects in them slide.
* FileMaker marks a part that holds an object with « Also resize enclosing
  part » (`docs/FORMAT.md`), and does not shorten a part without the mark.
  BaseCraft goes by the objects alone.
* In a layout that prints in columns, a new row starts below the tallest
  record of the row before. Down the page, each record starts where the one
  above it ends.

## What shrinks

| Object that slides up | Its height on paper |
| --- | --- |
| Edit box, drop-down list, pop-up menu or calendar, with its text at the top | Its lines, its padding, and above and below them its border or 1 point, whichever is more. Empty: 0, whatever its padding and border |
| The same, turned a quarter | The length of its longest line instead of its lines |
| A field with its text at the middle or bottom | As in the layout, even empty |
| Checkbox set, radio button set, container | As in the layout |
| Repeating field | Each repetition for itself: an empty one takes no space, and the next one takes its place |
| Text with merge fields, at the top | Like a field. A line with only empty merge fields goes. When it is the last one, the line end before it stays, and an empty line with it |
| The same, all merge fields empty | Its padding and its border, or 2 points without any. The box still shows |
| Any other text, a line, a shape | As in the layout |
| Portal | Its filled rows. Without any: 0 |

A field's fill and border take its new size. Nothing gets taller than in
the layout: a field whose lines do not fit keeps its height. (FileMaker puts
lines closer together than BaseCraft, for example 14 points apart in
12-point Helvetica Neue instead of 15, so the heights differ by that.)

## What is in the way

* A hidden object that does not slide is not in the way of anything, and
  the part's edge ignores it. This goes for « Hide when printing » and for
  « Hide object when ».
* A hidden object that slides counts as an empty field.
* A group's frame and the group's own sliding options do nothing. Each
  member follows its own options.
* A tab control moves as a whole. The objects in it keep their places and
  their sizes, whatever their options. 🔸 Slide controls are treated the
  same.
* A portal moves as a whole, too.

🔸 A blank record, printed to be filled in by hand, keeps its places in
BaseCraft.

## Sliding left

* An object that slides left keeps its distance to the rightmost object
  beside it: in the layout from where that one ends, on paper from the
  rightmost place where any of the objects beside it now ends.
* After an empty neighbor the distance goes too: the object takes that
  one's left edge. When the rightmost of several neighbors is empty, the
  object stands right after the others. When two neighbors end at the same
  place, the lower one decides.
* An object that overlaps its neighbor in the layout overlaps it as much on
  paper, but does not go past the left edge of an empty one.
* Two objects are beside each other when they share at least 8 points of
  height (8 counts, 7 does not). The left one may reach up to 7 points into
  the right one.
* A field with its text at the left shrinks to its widest line, without the
  spaces at the line's end. So does a text with merge fields. A centered,
  right-aligned or justified one keeps its width, even empty, and so does a
  text without merge fields.
* The width is the line's, rounded to a whole point, and 1 point more, then
  the padding and on each side the border or 1 point, whichever is more. An
  empty field is 0 wide. A text whose merge fields are all empty keeps those
  3 points, its padding and the distance after it.
* A field turned a quarter is as wide as its lines are high, plus on each
  side its border or 1 point. A repeating field is as wide as its widest
  repetition. Checkbox sets, 🔸 radio button sets and containers keep their
  width, even empty.
* 🔸 A text or a value whose paragraphs have alignments of their own shrinks
  only when all of them are aligned to the left.
* A portal keeps its width. Without any row it counts as empty.
* What is in the way is the same as for sliding up.
* All of this uses the places in the layout, before anything slides up.
