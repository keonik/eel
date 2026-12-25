import json
import random
import sys

per = int(sys.argv[1]) if len(sys.argv) > 1 else 8
rng = random.Random(int(sys.argv[2]) if len(sys.argv) > 2 else 1)
with open("tests/corpus/graphql.json") as f:
    cases = json.load(f)

PIECES = [
    "{", "}", "[", "]", "(", ")", ":", ",", ".", "...", "!", "$", "&", "=", "@", "|", '"', '"""', "\\", "\\u{41}", "\\uD83D", "#", "\n", " ", "\r", "\ufeff",
    "1", "-2.5e+3", "0", "01", "on", "true", "null", "type", "extend", "implements", "interface", "union", "enum", "input", "schema", "scalar", "directive", "repeatable",
    "query", "mutation", "fragment", "OBJECT", "FIELD", "$v", "@d(a: 1)", "(a: [Int!] = [1])", "{ a }", '"d" ', "type T { f: Int }\n", "extend enum E { A }\n", "é",
]


def mutate(source):
    for _ in range(rng.choice([1, 1, 1, 2, 3])):
        lines = source.split("\n")
        at = rng.randrange(len(source) + 1)
        kind = rng.randrange(7)
        if kind == 0:
            source = source[:at] + rng.choice(PIECES) + source[at:]
        elif kind == 1:
            source = source[:at] + source[at + rng.choice([1, 1, 2, 5]):]
        elif kind == 2:
            source = source[:at] + rng.choice(PIECES) + source[at + 1:]
        elif kind == 3:
            i = rng.randrange(len(lines))
            lines.insert(rng.randrange(len(lines) + 1), lines[i])
            source = "\n".join(lines)
        elif kind == 4:
            del lines[rng.randrange(len(lines))]
            source = "\n".join(lines)
        elif kind == 5:
            i, j = rng.randrange(len(lines)), rng.randrange(len(lines))
            lines[i], lines[j] = lines[j], lines[i]
            source = "\n".join(lines)
        else:
            words = source.split(" ")
            i, j = rng.randrange(len(words)), rng.randrange(len(words))
            words[i] = words[j]
            source = " ".join(words)
    return source


out = [mutate(c["source"]) for c in cases if len(c["source"]) < 4000 for _ in range(per)]
json.dump(out, sys.stdout)
