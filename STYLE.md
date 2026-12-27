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

## 2. Don't leak working state through parameters

A function changes a parameter only when that change is what the caller asked for. Counters, stacks and best-so-far
values that it needs along the way are local variables. `&mut self` is a parameter too, so moving the working state
into fields doesn't hide it. It only makes inputs, scratch space and results look alike.

```rust
// Avoid: `run` leaves its stack and its best-so-far behind in `search`
let mut search = Search::new(board, pot, player);
search.run(&usable, target);
let plan = search.best;

// Prefer: the working state is gone by the time this returns
let plan = planner.plan(word, target);
```

`game.fish(player, now)` changes `game` too, and that's fine: a fished tile is what the caller wanted. To tell the two
apart, ask whether anyone still wants the changed object afterwards, other than to pick the result out of it.

An iterator may keep its place in its own private fields. Its caller only ever sees the items.

## 3. One function, one job

There are two ways to break this, and the second is easier to miss.

**Jobs in series.** A function does X, then Y, then Z. Make each one a function, and have another call the three in turn.

**Jobs in parallel.** A function does X and Y in the same pass, usually because both need the same loop. The sign is
two outputs that no caller wants together: whenever one matters, the work for the other was wasted.

```rust
// Avoid: one pass that looks for the best plan and also for a reason to refuse.
// If there is a best plan, nobody reads only_rearranged. If there isn't, best is empty.
fn run(&mut self, usable: &[(usize, Counts)], left: Counts) {
    // ...
    if nothing_added && self.steals.len() == 1 {
        self.only_rearranged = Some(self.steals[0]);
    } else {
        self.consider(left); // may replace self.best
    }
    // ...
}

// Prefer: two functions, and the second runs only if the first finds nothing
fn best_plan(&self, target: &Counts) -> Option<Plan>;
fn same_letters(&self, target: &Counts) -> Option<WordId>;
```

If the jobs really do share a loop, move the loop into an iterator that both can use. Often they don't need to: once
it stood alone, the second job here was a single comparison of letters.

## 4. Every fact has one home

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

## 5. Group fields that change together

When a struct passes about a dozen fields, look for the smaller ones inside it. Good candidates are fields that are
always updated together, fields that share a prefix, and a set of fields that some methods use while ignoring all
the others. Move those methods along with the fields, and make the fields private.

Don't split by count alone. A plain list of settings can be long and still be easy to read.

## 6. Change the shape first, then add the feature

A feature should look as if the code had been designed with it in mind. When it doesn't fit, first reshape the code
without changing what it does, then add the feature. Make those separate commits, so each can be read on its own.
The size of the diff is not the measure. The code that's left is.

Signs that a feature is being squeezed in:

- a flag that switches off part of what a type normally does
- a side table with extra facts about something that already has a type
- a second method that has to be called after the first
- a new field that repeats what another one says

The same goes for making things faster. Measure before and after, and keep the interface as clear as it was.

## Smaller rules

- If something can fail and the caller may want to know why, return a `Result` with the reason in it.
- A type or function gets a comment saying what it is or does, unless its name and signature already say it all.
  Comments inside a function say why, not what.
- Name things after the game: fish, pot, claim, steal. One word for each idea, and one idea for each word.
- `cargo clippy --all-targets` has no warnings.
