#!/usr/bin/env python3
"""Build data/next.txt (next-word suggestions) from Tatoeba's English sentences.

Usage: tools/build_next.py eng_sentences.tsv.bz2 > data/next.txt

Get the input from https://tatoeba.org/en/downloads (per-language export,
English sentences). The sentences are licensed CC BY 2.0 FR.

Each output line is a word followed by up to SLOTS words that come after it,
most common first, with counts: "how to:8957 many:4371 ...". Only words in
data/words.txt are used, in its spelling ("I'm", "don't").

Proper nouns are left out: Tatoeba's sentences use "Tom" and "Mary"
everywhere, and a name is rarely the one you mean. A word counts as a proper
noun if it is capitalized in at least 80% of its uses after the start of a
sentence. "I" and its contractions are kept, and so are days, months and
languages (KEEP_CAPITALIZED).
"""

import bz2
import collections
import os
import re
import sys

SLOTS = 5
MIN_COUNT = 3
PROPER_SHARE = 0.8
DAYS = "monday tuesday wednesday thursday friday saturday sunday"
MONTHS = "january february march april may june july august september october november december"
LANGUAGES = (
    "english spanish french german italian portuguese dutch russian polish ukrainian czech greek "
    "swedish norwegian danish finnish icelandic hungarian romanian bulgarian serbian croatian "
    "turkish arabic hebrew persian hindi urdu bengali punjabi tamil chinese mandarin cantonese "
    "japanese korean vietnamese thai indonesian malay tagalog swahili latin esperanto"
)
KEEP_CAPITALIZED = {"i", "i'm", "i'll", "i've", "i'd", *DAYS.split(), *MONTHS.split(), *LANGUAGES.split()}

here = os.path.dirname(os.path.abspath(__file__))
forms = {}
for line in open(os.path.join(here, "..", "data", "words.txt"), encoding="utf-8"):
    form = line.split()[0]
    forms[form.lower()] = form

# Not after a digit: "5th" is not the word "th".
token = re.compile(r"(?<![0-9A-Za-z])[A-Za-z]+(?:'[A-Za-z]+)?")
clause_break = re.compile(r"[.,;:!?\"()\[\]{}…—–]| - ")

pairs = collections.Counter()
capitalized = collections.Counter()
inner_uses = collections.Counter()

with bz2.open(sys.argv[1], "rt", encoding="utf-8") as f:
    for line in f:
        parts = line.rstrip("\n").split("\t")
        if len(parts) < 3:
            continue
        sentence = parts[2].replace("’", "'")
        first = True
        for clause in clause_break.split(sentence):
            words = token.findall(clause)
            for i, w in enumerate(words):
                if not (first and i == 0):
                    inner_uses[w.lower()] += 1
                    if w[0].isupper():
                        capitalized[w.lower()] += 1
            if words:
                first = False
            lower = [w.lower() for w in words]
            for a, b in zip(lower, lower[1:]):
                if a in forms and b in forms:
                    pairs[(a, b)] += 1


def proper(w):
    if w in KEEP_CAPITALIZED:
        return False
    uses = inner_uses[w]
    return uses > 0 and capitalized[w] / uses >= PROPER_SHARE


followers = collections.defaultdict(list)
for (a, b), n in pairs.items():
    if n >= MIN_COUNT and not proper(a) and not proper(b):
        followers[a].append((n, b))

dropped = sorted((w for w in forms if proper(w)), key=lambda w: -inner_uses[w])
print(f"left out {len(dropped)} proper nouns, most used: {' '.join(dropped[:25])}", file=sys.stderr)

for a in sorted(followers):
    top = sorted(followers[a], key=lambda nb: (-nb[0], nb[1]))[:SLOTS]
    print(forms[a] + " " + " ".join(f"{forms[b]}:{n}" for n, b in top))
