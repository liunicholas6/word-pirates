# Code style

This code is written to be read. Someone who opens a file for the first time should be able to tell what
each piece does from its types and names, before reading any function bodies.

The examples come from this game. They are in Rust, but the page's TypeScript follows the same ideas.

## 1. Give each kind of value its own type

An alias is only a nickname. The compiler lets a `WordId` alias stand in for any other number, and the editor
shows `u32`.

```rust
// Avoid
type WordId = u32;

// Prefer
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
struct WordId(u32);
```

A wrapper is also where the operations live, so that callers say what they mean and don't write loops.

```rust
// Avoid: every caller knows that letters are numbered from b'a'
for i in 0..26 {
    missing[i] = target[i].saturating_sub(pot[i]);
}

// Prefer
let missing = target.shortfall(&pot);
```

- Do this for ids, for letters, for collections with operations of their own (`Counts`), and for numbers with
  different units that could be mixed up, such as a moment and a duration.
- Check the value where it's made. If a `Letter` is always a to z, only its constructor can say so. A letter that
  a player can't see is then an `Option<Letter>`, not a `Letter` holding `'?'`.
- Overload an operator only if it can't surprise anyone. `a + b` on `Counts` is clear. `a - b` is fine where `b` is
  known to fit in `a`, and should panic otherwise. Where it may not fit, use a named method.
- A tuple with more than two parts, or one that leaves the function it's made in, should be a struct with named
  fields. That includes sort keys: derive `Ord` on a `Rank` struct instead of comparing `(usize, isize, usize, isize)`.

## 2. If a question only makes sense after another, answer both at once

A caller who has read only the signatures shouldn't be able to call a method at the wrong moment and get
nonsense back.

```rust
// Avoid: why_not means nothing unless plan returned None, and nothing says so
fn plan(&self, word: &str) -> Option<Plan>;
fn why_not(&self, word: &str) -> Reject;

// Prefer
fn plan(&self, word: &str) -> Result<Plan, Reject>;
```

Not every precondition is bad. Take the first of these that works:

1. **Put it in the return type.** `Result`, `Option` or an enum holds exactly what is true in each case.
2. **Put it in the argument or receiver type.** A method that needs a running game takes a type that only exists
   while a game is running.
3. **Assert it and document it**, when types can't express it, such as "this list is sorted".

## 3. Structs hold what lasts, functions hold work in progress

Changing a field is fine when the change is the point: `game.fish()` moves a tile, and the game goes on from there.
It's a problem when a struct holds the working variables of one computation. Then inputs, scratch space and
results sit side by side, and a reader can't tell which is which.

The test: **once the method returns, does anyone still want the object, other than to pick the result out of it?** If
not, it should be a function that returns the result, or an iterator.

```rust
// Avoid: make it, run it once, pick it apart
let mut search = Search::new(board, pot, player);
search.run(&usable, target);
search.best

// Prefer
best(ways(&usable, target))
```

When a method does change its receiver, the name and signature should say so. A `&mut self` method that also
returns a value returns what happened, as `fish` returns its events.

## 4. Generate, then choose

Code that finds the possibilities shouldn't know what they're for. If a result has fields that only some callers
look at, or fields that never matter at the same time, then it is doing the choosing for them.

```rust
// Avoid: one of these is always beside the point
struct Search { best: Option<Plan>, only_rearranged: Option<usize>, /* ... */ }

// Prefer: one source, and each caller takes what it needs
let best = planner.plans(word).into_iter().max_by_key(|p| planner.rank(p));   // for a bot
let choices = planner.plans(word);                                            // for a player who gets to pick
```

If the outcomes really are alternatives, use an enum with one variant for each, so that every field means something
whenever it's there.

## 5. Every fact has one home

If a value can be looked up or worked out from another, write a method. Two copies can disagree, and a reader has to
find out whether they ever do.

- **Things that are referred to by id live in one place, and that place hands out the ids.** Other code holds the id
  and looks up the rest. An append-only `Vec` with an id type for its index is enough. A map plus a separate
  `next_id` counter is not, because nothing ties the two together.
- **Everything about a thing is kept the same way.** If a tile's letter is a field on the tile, so is its curse. A
  side table keyed by tile id hides half of what a tile is.
- **What the rules know and what a player may see are different types.** Only the second is ever sent to a browser.
  Anything secret can then sit on the model without leaking.
- Keep a second copy only for speed, only after measuring, and keep it private to the type that keeps it up to date.
  Say in a comment what it is a copy of.

## 6. Group fields that change together

When a struct passes about a dozen fields, look for the smaller ones inside it. Good candidates are fields that are
always updated together, fields that share a prefix, and a set of fields that some methods use while ignoring all
the others. Move those methods along with the fields, and make the fields private.

Don't split by count alone. A plain list of settings can be long and still be easy to read.

## 7. Change the shape first, then add the feature

A feature should look as if the code had been designed with it in mind. When it doesn't fit, first reshape the code
without changing what it does, then add the feature. Make those separate commits, so each can be read on its own.
The size of the diff is not the measure. The code that's left is.

Signs that a feature is being squeezed in:

- a flag that switches off part of what a type normally does
- a side table with extra facts about something that already has a type
- a second method that has to be called after the first
- a new field that repeats what another one says

The same goes for making things faster. Measure before and after, and keep the interface as clear as it was.

## Comments and formatting

- A type or function gets a comment saying what it is or does, unless its name and signature already say it all.
  Comments inside a function say why, not what.
- Name things after the game: fish, pot, claim, steal. One word for each idea, and one idea for each word.
- `cargo clippy --all-targets` has no warnings.
