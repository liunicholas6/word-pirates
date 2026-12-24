#!/usr/bin/env python3
"""Precompute which words count as "another form" of which other words.

You only need this if you change the dictionary. The game reads the finished
data/words.tsv, so Python is not needed to play.

Output, one line per playable word:

    word <TAB> frequency <TAB> inflections <TAB> relatives

frequency   : Zipf score x 10 (0 = very rare, 70 = "the"). Bots use it as their vocabulary.
inflections : shorter words this one is an inflection of      (CARES -> CARE)
relatives   : shorter words that share its root in other ways (BAKER -> BAKE)

Only pairs that could come up in a steal are listed, that is, where the short
word's letters all appear in the long word.

Sources: MorphyNet (Wiktionary), WordNet 3.1, lemminflect, wordfreq, plus the
hand-checked exceptions in tools/exceptions.txt.
"""
import argparse, collections, itertools, re
from pathlib import Path

import lemminflect
from wordfreq import zipf_frequency

HERE = Path(__file__).resolve().parent
ap = argparse.ArgumentParser()
ap.add_argument("--words", required=True, help="plain word list, one per line")
ap.add_argument("--morphynet", required=True, help="folder with the two eng.*.v1.tsv files")
ap.add_argument("--wordnet", required=True, help="WordNet 3.1 database folder")
ap.add_argument("--out", default=str(HERE.parent / "data" / "words.tsv"))
args = ap.parse_args()

words = sorted({w.strip().lower() for w in open(args.words) if w.strip()})
words = [w for w in words if len(w) >= 3 and w.isascii() and w.isalpha()]
W = set(words)
zipf = {w: zipf_frequency(w, "en") for w in words}
ok = re.compile(r"^[a-z]{3,}$").match

# ---------------------------------------------------------------- WordNet
wn_vocab, wn_links = set(), set()
syn = {}
def alike(a, b):
    """WordNet links HEAT to THERMAL. Keep only pairs that share a visible stem."""
    n = min(3, len(min(a, b, key=len)) - 1)
    return any(a[i:i + n] in b for i in range(len(a) - n + 1))
for pos in ("noun", "verb", "adj", "adv"):
    for line in open(f"{args.wordnet}/data.{pos}", encoding="latin1"):
        if line.startswith("  "):
            continue
        f = line.split(" | ")[0].split()
        n = int(f[3], 16)
        lem = [re.sub(r"\(.*", "", f[4 + 2 * i]) for i in range(n)]
        p = 4 + 2 * n
        ptrs = [f[p + 1 + 4 * i: p + 5 + 4 * i] for i in range(int(f[p]))]
        syn[(f[2].replace("s", "a"), f[0])] = (lem, ptrs)
        wn_vocab.update(l for l in lem if ok(l))
for lem, ptrs in syn.values():
    for sym, off, pos, st in ptrs:
        if st == "0000" or sym not in ("+", "\\", "<"):   # derivation, pertainym, participle
            continue
        tgt = syn.get((pos.replace("s", "a"), off))
        if tgt:
            a, b = lem[int(st[:2], 16) - 1], tgt[0][int(st[2:], 16) - 1]
            if ok(a) and ok(b) and a != b and alike(a, b):
                wn_links.add((a, b) if (len(a), a) < (len(b), b) else (b, a))

# ---------------------------------------------------------------- exceptions
unrelated, related = set(), set()
for line in open(HERE / "exceptions.txt"):
    line = line.split("#")[0].split()
    if not line:
        continue
    kind, base, *others = line
    for o in others:
        (unrelated if kind == "unrelated" else related).add((base, o))

# ---------------------------------------------------------------- inflections
infl = collections.defaultdict(set)              # form -> lemmas
def add_infl(base, form):
    if base != form and ok(base) and ok(form) and (base, form) not in unrelated:
        infl[form].add(base)

for line in open(f"{args.morphynet}/eng.inflectional.v1.tsv", encoding="utf8"):
    base, form = line.split("\t")[:2]
    if form in W and ok(base) and base in W:
        add_infl(base, form)
for w in words:
    for lemmas in lemminflect.getAllLemmas(w).values():
        for l in lemmas:
            if l in W:
                add_infl(l, w)
    # British and American spellings of one word: ORGANISE/ORGANIZE, COLOUR/COLOR.
    for a, b in ((r"([iy])z(?=(e|es|ed|er|ers|ing|ation|ations|able)$)", r"\1s"), (r"our", "or")):
        v = re.sub(a, b, w)
        if v != w and v in W and len(v) >= (7 if "z" in w else 4):
            add_infl(v, w)
    # Regular endings catch rare words that no lexicon lists. A base that already ends
    # in S is skipped, so CARES -> CARESS and PRINCES -> PRINCESS stay legal.
    if w.endswith("s") and not w.endswith("ss") and w[:-1] in W and not w[:-1].endswith("s"):
        add_infl(w[:-1], w)
    if w.endswith("es") and w[:-2] in W and re.search(r"(s|x|z|ch|sh|o)$", w[:-2]):
        add_infl(w[:-2], w)
    if w.endswith("ies") and w[:-3] + "y" in W:
        add_infl(w[:-3] + "y", w)
    for suf in ("ed", "ing") if not infl[w] else ():
        stem = w[:-len(suf)]
        if w.endswith(suf) and len(stem) >= 3:
            # Only trust the ending when the whole set exists: BAKED and BAKING and BAKES.
            other = stem + ("ing" if suf == "ed" else "ed")
            cands = {stem, stem + "e"}
            if len(stem) > 3 and stem[-1] == stem[-2]:
                cands.add(stem[:-1])
            if other in W:
                for c in cands:
                    if c.endswith("s") and c[:-1] in W:
                        continue                 # ERAS + ED is not how ERASED is made
                    if c in W and (c + "s" in W or c + "es" in W):
                        add_infl(c, w)

# ---------------------------------------------------------------- derivations
# These endings usually change a word transparently, so MorphyNet alone is enough.
TRANSPARENT = set("""un re non over out under pre mis dis de anti co counter fore inter sub super
up down semi multi be self mid post ultra hyper micro mini in im ir il en em trans pro
ly ness less ful able ible ability ibility like ish ship hood dom wise ward wards ways
ize ise ization isation ism ist istic ic ical ically ity ment ation ition ion ing ings ed
ous eous ious ive er est iest ier or ee ess ery ry y ie al ial ually ally ify ified ance ence ancy ency
ant ent ary ory ate age eer ster some let ling th en ar ette ine ite n t""".split())
# With these, MorphyNet is full of coincidences (MAST/MASTER, TAP/TAPER). When both words are in
# WordNet, WordNet has to agree. Common words were checked by hand instead: see exceptions.txt.
RISKY = set("er or y ie en al ate age ar ery ry ee let ling th ette ine ite n t a be de pro co em ant ent ary ory ion ess ster on".split())
COMMON = 3.3
COMPOUND = re.compile(r".{3,}(line|page|site)$").match
# MorphyNet files compounds as suffixes. SHOW -> SHOWMAN is a compound, and compounds are allowed.

deriv = collections.defaultdict(set)             # derived -> bases
dropped = []
for line in open(f"{args.morphynet}/eng.derivational.v1.tsv", encoding="utf8"):
    a, b, _, _, affix, _ = line.rstrip("\n").split("\t")
    if not (ok(a) and ok(b)) or a == b or affix not in TRANSPARENT:
        continue
    if (a, b) in unrelated or len(a) >= len(b) + 3:
        continue
    pair = (a, b) if (len(a), a) < (len(b), b) else (b, a)
    if COMPOUND(b):
        continue
    common = min(zipf.get(a, 0), zipf.get(b, 0)) >= COMMON
    if affix in RISKY and not common and a in wn_vocab and b in wn_vocab and pair not in wn_links:
        dropped.append((a, b, affix))
        continue
    deriv[b].add(a)
for a, b in wn_links:
    if (a, b) not in unrelated:
        deriv[b].add(a)
for a, b in related:
    deriv[b].add(a)

# ---------------------------------------------------------------- group by shared root
def closure(w, use_deriv):
    """Every word that w is built from, itself included."""
    seen, todo = {(w, False)}, [(w, False)]
    while todo:
        x, derived = todo.pop()
        nxt = []
        # FOUNDATION comes from FOUND, but not from FIND: once a derivation has been undone,
        # only -ING and -ED words (SURPRISINGLY <- SURPRISING <- SURPRISE) reduce further.
        if not derived or x.endswith(("ing", "ed")):
            nxt += [(y, derived) for y in infl.get(x, ())]
        if use_deriv:
            nxt += [(y, True) for y in deriv.get(x, ())]
        for n in nxt:
            if n not in seen:
                seen.add(n); todo.append(n)
    return {x for x, _ in seen}

def pairs(use_deriv):
    groups = collections.defaultdict(list)
    for w in words:
        for a in closure(w, use_deriv):
            groups[a].append(w)
    cnt = {}
    def c(w):
        if w not in cnt: cnt[w] = collections.Counter(w)
        return cnt[w]
    out = collections.defaultdict(set)
    for a, g in groups.items():
        g.sort(key=len)
        for s, l in itertools.combinations(g, 2):
            if len(s) < len(l) and (s, l) not in unrelated and not (c(s) - c(l)):
                out[l].add(s)
    return out

inflected = pairs(False)
everything = pairs(True)

def vocabulary(w):
    """KANE, MARA and RILEY are playable, but they score high only because they are names.
    Mark words that no dictionary of ordinary words lists as rarer, so bots don't lean on them."""
    ordinary = any(x in wn_vocab for x in closure(w, False))
    return zipf[w] if ordinary or zipf[w] >= 5.3 else zipf[w] / 2

with open(args.out, "w") as f:
    for w in words:
        i = inflected.get(w, set())
        r = everything.get(w, set()) - i
        f.write(f"{w}\t{round(vocabulary(w)*10)}\t{','.join(sorted(i))}\t{','.join(sorted(r))}\n")

# An exception that is still blocked through some longer route needs another line in the file.
for a, b in sorted(unrelated):
    forms = [w for w in words if b in closure(w, False) and a in everything.get(w, ())]
    if forms:
        print(f"still related: {a} -> {' '.join(forms)}")
print(len(words), "words;", sum(map(len, inflected.values())), "inflection pairs;",
      sum(len(everything[w] - inflected.get(w, set())) for w in list(everything)), "other same-root pairs")
