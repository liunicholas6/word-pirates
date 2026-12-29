//! Letters, and how many there are of each.

use serde::{Deserialize, Serialize, Serializer};
use std::fmt;
use std::ops::{Add, AddAssign, Sub};

const ALPHABET: usize = 26;

/// A letter from a to z.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Letter(u8);

impl Letter {
    /// Nothing if `c` isn't a lower case letter from a to z.
    pub fn new(c: char) -> Option<Self> {
        c.is_ascii_lowercase().then(|| Self(c as u8 - b'a'))
    }

    /// From a to z.
    pub fn all() -> impl Iterator<Item = Self> {
        (0..ALPHABET as u8).map(Self)
    }

    /// The letters of `word`, in order. Skips everything else.
    pub fn each_in(word: &str) -> impl Iterator<Item = Self> + '_ {
        word.chars().filter_map(Self::new)
    }
}

impl From<Letter> for char {
    fn from(letter: Letter) -> char {
        (b'a' + letter.0) as char
    }
}

impl FromIterator<Letter> for String {
    fn from_iter<I: IntoIterator<Item = Letter>>(letters: I) -> Self {
        letters.into_iter().map(char::from).collect()
    }
}

impl fmt::Display for Letter {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        char::from(*self).fmt(f)
    }
}

impl fmt::Debug for Letter {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        char::from(*self).fmt(f)
    }
}

impl Serialize for Letter {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_char((*self).into())
    }
}

/// How many there are of each letter. Counts up to 255, which is more than any word needs.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Counts([u8; ALPHABET]);

impl Counts {
    pub const NONE: Self = Self([0; ALPHABET]);

    /// From a to z.
    pub const fn new(counts: [u8; ALPHABET]) -> Self {
        Self(counts)
    }

    /// The letters of `word`.
    pub fn of(word: &str) -> Self {
        Letter::each_in(word).collect()
    }

    /// From a to z.
    pub fn as_array(&self) -> &[u8; ALPHABET] {
        &self.0
    }

    pub fn at(&self, letter: Letter) -> u8 {
        self.0[letter.0 as usize]
    }

    /// How many letters there are in all.
    pub fn total(&self) -> usize {
        self.0.iter().map(|&n| n as usize).sum()
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::NONE
    }

    /// The letters themselves, in alphabetical order.
    pub fn letters(&self) -> impl Iterator<Item = Letter> + '_ {
        Letter::all().flat_map(|l| std::iter::repeat(l).take(self.at(l) as usize))
    }

    /// Whether `other` has all of these letters.
    #[inline(always)] // Bots ask this about every word they know. A call would cost more than the answer.
    pub fn fits_in(&self, other: &Self) -> bool {
        // Looks at every letter even after one doesn't fit, which the compiler turns into a few vector
        // instructions.
        self.0.iter().zip(&other.0).fold(true, |ok, (mine, theirs)| ok & (mine <= theirs))
    }

    /// The letters of these that `other` doesn't have.
    pub fn missing_from(&self, other: &Self) -> Self {
        self.each_with(other, u8::saturating_sub)
    }

    /// As many of each letter as whichever of the two has more.
    pub fn most(&self, other: &Self) -> Self {
        self.each_with(other, u8::max)
    }

    /// Take out one `letter`. Returns whether there was one.
    pub fn take(&mut self, letter: Letter) -> bool {
        let n = &mut self.0[letter.0 as usize];
        let found = *n > 0;
        *n -= found as u8;
        found
    }

    #[inline(always)]
    fn each_with(&self, other: &Self, f: impl Fn(u8, u8) -> u8) -> Self {
        Self(std::array::from_fn(|i| f(self.0[i], other.0[i])))
    }
}

impl Add for Counts {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        self.each_with(&other, u8::saturating_add)
    }
}

impl AddAssign for Counts {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl Sub for Counts {
    type Output = Self;

    /// Panics unless `other` fits in these. See `missing_from` for when it may not.
    fn sub(self, other: Self) -> Self {
        assert!(other.fits_in(&self), "can't take {other:?} from {self:?}");
        self.each_with(&other, u8::wrapping_sub)
    }
}

impl FromIterator<Letter> for Counts {
    fn from_iter<I: IntoIterator<Item = Letter>>(letters: I) -> Self {
        let mut counts = Self::NONE;
        for l in letters {
            let n = &mut counts.0[l.0 as usize];
            *n = n.saturating_add(1);
        }
        counts
    }
}

impl fmt::Debug for Counts {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("\"")?;
        self.letters().try_for_each(|l| write!(f, "{l}"))?;
        f.write_str("\"")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_to_z_are_letters() {
        assert_eq!(Letter::all().collect::<String>(), "abcdefghijklmnopqrstuvwxyz");
        assert!(['A', '?', 'é', '{', '`'].iter().all(|&c| Letter::new(c).is_none()));
        assert_eq!(Letter::each_in("a-Bé z").collect::<String>(), "az");
    }

    #[test]
    fn counts_add_up() {
        let (tea, team) = (Counts::of("tea"), Counts::of("team"));
        assert!(tea.fits_in(&team) && !team.fits_in(&tea));
        assert_eq!((team - tea, team.missing_from(&tea), tea.missing_from(&team)), (Counts::of("m"), Counts::of("m"), Counts::NONE));
        assert_eq!((tea + Counts::of("eat"), tea.most(&Counts::of("tt"))), (Counts::of("teatea"), Counts::of("teat")));
        assert_eq!(format!("{:?}", Counts::of("steam")), "\"aemst\"");
    }

    #[test]
    fn letters_run_out() {
        let mut c = Counts::of("see");
        let e = Letter::new('e').unwrap();
        assert_eq!([c.take(e), c.take(e), c.take(e)], [true, true, false]);
        assert_eq!((c, c.total()), (Counts::of("s"), 1));
    }

    #[test]
    #[should_panic(expected = "can't take")]
    fn taking_letters_that_are_not_there_panics() {
        let _ = Counts::of("tea") - Counts::of("team");
    }
}
